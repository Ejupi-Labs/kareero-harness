import { asksAboutEmployer, createEmployerAnswer, createNeverApply } from './never-apply';
import { deliveryRefusals, isDeliveryRefusal } from './delivery-refusals';
import { createAssessmentAdapter } from './local-assessments';
import { mountVacancyCheck, type VacancyCheckAdapter } from './vacancy-check';
import { personalLetterRefusal } from './personal-letter-delivery';
import { mountVacancyAssessment } from './vacancy-assessment';
import { mountApplicationPacket, mountEnteredApplication, preventRepeatedPacketOpen, type ApplicationProfile, type PacketDepartureApproval, type PersonalPacketWord, type RegisterGoalPacket } from './application-packet';
import './agent-session.css';
import { changedBrowserChoiceWarning, watchChangedChoiceWarning } from './agent-session-warning';
import { visibleResultText } from './visible-result-text';
import {
  agentToolOutcome, isDelivery, manualListingId, validSearchTerms, type AgentAction, type AgentAdapter, type AgentApplication, type AgentChoices, type AgentContextScope,
  type AgentModelChoice, type AgentMutation, type AgentResult, type AgentSnapshot, type AgentTurn,
  type AgentVacancy, type AgentPacket, type AgentAccountChoice, type CampaignMailPacket, type ReadAgentChoices, type SavedVacancySearch,
} from './local-agent-session';
import { isGoalId, type Goal } from './local-goals';
import type { CapturedPacketEntry } from './captured-packet';
import { browserAssessmentId, type BrowserInbox, type BrowserListing } from './browser-listings';
import { browserListingEvidence, consistentBrowserListings, exactCapture } from './browser-inbox';
import { savedTime } from './saved-opportunities';
import { focusWithoutMovingReadingPosition, focusWorkspaceControl, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';
import { isListingEnterModifier, listingEnterKey, type ListingEnterPress } from './listing-decision';
import { isManualListing, type ManualListing } from './local-manual-listings';
import { manualListingEvidence } from './manual-listings';
import { trimUnicodeWhitespace } from './unicode-whitespace';
import { createReplyHistory } from './agent-reply-history';
import { acceptedCaption, describeApplicationChoice, showAcceptedApplication } from './accepted-application-navigation';
import { receiptFor, sameReceipt, type Acceptance, type ReplyRequest } from './employer-reply';
import { readCapturedAttachments, sameCapturedAttachments, type CapturedAttachments } from './local-packets';
import { mailTarget, matchingCapturedPacket, matchingCapturedApplication, sameVacancy,
  type CapturedMailIntent, type MailReviewAction } from './captured-mail';

export type AgentView = {
  instruction?: string; terms?: string; returnFocus?: string; handback?: AgentAction;
  returnPacketVacancy?: AgentVacancy;
  searchSavedVacanciesFirst?: boolean; savedVacancySearchTerms?: string;
  choosingSource?: boolean;
  // One deliberate arrival from the saved-goal heading, never a tool return.
  openSavedSearch?: boolean; savedSearchOpeningPress?: ListingEnterPress | KeyboardEvent[];
  // Source tools can temporarily unmount this view. Await the same attempt on
  // return without sending it again or persisting any inspection evidence.
  pendingSearch?: SavedSearchAttempt;
  pendingReplies?: Map<string, ReplyRequest>;
  campaignMail?: { packet: CampaignMailPacket; title: string };
  capturedMail?: CapturedMailIntent;
  mailDraft?: MailDraft;
};
type Options = {
  goal: Goal;
  adapter: AgentAdapter;
  readChoices: ReadAgentChoices;
  readBrowserListings: BrowserInbox['forGoal'];
  profile?: ApplicationProfile;
  makeId: () => string;
  view: AgentView;
  back: () => void;
  connections: (opener: HTMLButtonElement) => void;
  inbox: () => void;
  online: () => void;
  verifiedOpenings?: () => void;
  verifiedOpeningHistory?: () => void;
  historyReturnPress?: ListingEnterPress;
  panta: () => void;
  assess: (vacancyId: string) => void;
  packet: (vacancyId: string, entry?: Extract<CapturedPacketEntry, { origin: 'agent' }>) => void;
  campaignPacket?: () => void;
  gmailApprovals?: () => void;
  vacancyCheck?: VacancyCheckAdapter;
  returnCapturedMail?: (packet: AgentPacket | null) => void;
  registerPacket?: RegisterGoalPacket;
  leave?: (enter: () => void, opener: HTMLButtonElement,
    authority?: { signal: AbortSignal; current(): boolean; verify(): Promise<boolean> }) => void;
};
type MailDraft = { binding: string | null; accountGeneration: string; recipient: string; subject: string; body: string };
type CapturedReviewAttempt = { action: MailReviewAction; account: AgentAccountChoice; existing: string[]; revision: number };
type CapturedFlow = {
  intent: CapturedMailIntent; target: AgentVacancy | null;
  phase: 'waiting' | 'offer' | 'ready' | 'blocked' | 'uncertain-use' | 'uncertain-review' | 'reviewed';
  message: string; basis: string | null; busy: boolean; attempt?: CapturedReviewAttempt;
};
type ModelReview = {
  model: AgentModelChoice;
  revision: number;
  instruction: string;
  scope: AgentContextScope;
  note: string | null;
  vacancy: AgentVacancy | null;
  savedVacancySearch: SavedVacancySearch | null;
};
type Request = { requestId: string; expectedRevision: number; mutation: AgentMutation };
type SavedSearchRequest = Request & { mutation: {
  command: 'update_goal_agent_session';
  action: { kind: 'search_saved_vacancies'; terms: string };
} };
type SavedSearchAttempt = { request: SavedSearchRequest; response: Promise<AgentResult> };
type SearchFeedback =
  | { kind: 'loading'; terms: string; retrying: boolean; replaying: boolean }
  | { kind: 'complete'; terms: string; revision: number }
  | { kind: 'advanced'; terms?: never; revision: number }
  | { kind: 'failed'; terms: string; message: string; checkFirst: boolean }
  | { kind: 'unconfirmed'; terms: string; message: string; checked: boolean };
type ListingPreparation = {
  kind: 'embedded' | 'manual-packet';
  editor: HTMLElement;
  takePersonalWording?(): PersonalPacketWord[];
  requestLeave?(from: HTMLElement, leave: () => void, destination: string): void;
  holdsWords?(): boolean;
  nothingEntered?(): boolean;
  dispose(): void;
};
let nextPersonalReference = 0;
type ListingInspection = {
  item: AgentVacancy;
  control: HTMLButtonElement;
  top: number;
  message: HTMLElement;
  body: HTMLElement;
  header: HTMLElement;
  actions: HTMLElement;
  back: HTMLButtonElement;
  preparation?: ListingPreparation;
  cancelPreparationRead?: () => void;
  browserPersonal?: boolean;
  sourceUnavailable?: boolean;
  applicationHistory?: { render(): void; dispose(): void; cancelRead(): void; end(): void };
};

function isLocalSearch(request: Request): request is SavedSearchRequest {
  return request.mutation.command === 'update_goal_agent_session' && request.mutation.action.kind === 'search_saved_vacancies';
}

function sameSummary(left: AgentVacancy, right: AgentVacancy) {
  return left.id === right.id && left.provider === right.provider && left.observedAt === right.observedAt
    && left.title === right.title && left.employer === right.employer;
}

function capturedVacancy(item: AgentVacancy) {
  const [kind, receipt, operation, digest, ...rest] = item.id.split(':');
  return item.provider === 'Browser' && kind === 'browser' && !rest.length && isGoalId(receipt) && isGoalId(operation)
    && /^[a-f0-9]{64}$/u.test(digest);
}

function packetViewKey(state: AgentSnapshot) {
  const choice = state.context.selectedVacancy;
  const packet = state.packet?.vacancyId === choice?.id ? state.packet : null;
  return JSON.stringify([state.context.selectedVacancyId, choice?.id, choice?.title, choice?.employer,
    choice?.provider, choice?.observedAt, packet]);
}

const planState = { ready: 'Ready', pending: 'Pending', complete: 'Complete', blocked: 'Blocked' };
const recentSavedVacancies = 'Recent saved vacancies';
const savedSearchFailure = 'Could not read saved vacancies for this goal.';
const searchingSavedVacancies = 'Searching saved vacancies…';
const laterSessionResults = 'The session changed. Showing the latest saved results.';

function savedMatchCount(count: number) {
  if (count === 0) return 'No saved vacancies match this search.';
  if (count === 20) return '20 saved results shown.';
  return count === 1 ? '1 saved vacancy matched.' : count + ' saved vacancies matched.';
}
const planLinks = {
  search: ['agent-opportunities', 'Go to opportunities'],
  assessment: ['agent-assessment', 'Go to assessment'],
  materials: ['agent-materials', 'Go to materials'],
  mandate: ['agent-applications', 'Go to application review'],
  delivery: ['agent-applications', 'Go to delivery'],
  followup: ['agent-applications', 'Go to follow-up'],
} as const;
const turnState: Record<AgentTurn['status'], string> = {
  running: 'Running', complete: 'Complete', stopped: 'Stopped', disconnected: 'Disconnected',
  interrupted: 'Interrupted', budget_exhausted: 'Budget reached', model_unavailable: 'Model unavailable',
  model_output_invalid: 'Model response could not be used',
  tool_unavailable: 'Saved vacancy search unavailable',
};
const deliveryState: Record<AgentApplication['status'], string> = {
  review: 'Ready for review', approved: 'Approved to send', revoked: 'Approval revoked',
  sending: 'Send in progress', sent: 'Gmail accepted the application',
  not_sent: 'Not submitted', uncertain: 'Submission unconfirmed',
};
const failure: Record<Exclude<AgentResult, { ok: true }>['code'], string> = {
  // Each review, approval and send refusal; the entries below serve other actions.
  ...deliveryRefusals,
  stale_revision: 'This session changed. Check its current state before continuing.',
  request_conflict: 'This request conflicts with work already recorded. Check the current session.',
  validation: 'The current input could not be used. Review the fields and try again.',
  application_not_found: 'This application is no longer available.',
  duplicate_application: 'A matching application already exists. Check its outcome before continuing.',
  goal_not_found: 'This goal is no longer available.',
  vacancy_not_found: 'This saved vacancy is no longer available for the goal.',
  manual_listing_read_only: 'This Agent action cannot use a manually entered listing. Open the saved listing to prepare materials locally.',
  invalid_state: 'This action is unavailable in the current state. Check the session.',
  model_unavailable: 'The model is unavailable. You can continue with the saved goal and manual tools.',
  connection_unavailable: 'The connection is unavailable. Open Connections to check it.',
  unavailable: 'Kareero could not check the saved session. Check again or return to the goal. If this keeps happening, close Kareero and open it again.',
  unconfirmed: 'Kareero could not confirm this action. Check the saved session before continuing.',
};

const unconfirmedSave = 'Reviewing and approving send nothing. Kareero could not confirm that this was saved. Check the saved session before continuing.';

const refusalText = (result: Exclude<AgentResult, { ok: true }>, delivering = false) =>
  result.code === 'personal_letter_not_delivered' ? personalLetterRefusal(result.letterVersion)
    : delivering && isDeliveryRefusal(result.code) ? deliveryRefusals[result.code] : failure[result.code];

export function mountAgentSession(host: HTMLElement, options: Options) {
  const { goal, adapter, view } = options;
  const doc = host.ownerDocument;
  const openSavedSearch = view.openSavedSearch === true;
  // Kept across redraws, so that a result stays on the page.
  // One box for each place which names the check: the form and each open record.
  const vacancyChecks = new Map<string, { reference: string; view: ReturnType<typeof mountVacancyCheck> }>();
  const refreshVacancyChecks = (except?: string) => {
    for (const [place, check] of vacancyChecks) if (place !== except) check.view.refresh();
  };
  function vacancyCheck(parent: HTMLElement, packet: CampaignMailPacket, place: string, title: string) {
    if (!options.vacancyCheck || !('campaignId' in packet)) return;
    const { campaignId, assessmentId } = packet;
    const reference = campaignId + '/' + assessmentId;
    let shown = vacancyChecks.get(place);
    if (shown?.reference !== reference) {
      const view = mountVacancyCheck(doc, { campaignId, assessmentId }, {
        adapter: options.vacancyCheck, label: title,
        // The other boxes of this vacancy show the same saved answer.
        onResult: () => refreshVacancyChecks(place),
      });
      shown = { reference, view };
      vacancyChecks.set(place, shown);
    }
    parent.append(shown.view.element);
  }
  const openingPress = openSavedSearch ? view.savedSearchOpeningPress : undefined;
  delete view.openSavedSearch;
  delete view.savedSearchOpeningPress;
  const heldSearchKeys = new Set<string>();
  for (const start of Array.isArray(openingPress) ? openingPress : openingPress ? [openingPress.start] : []) {
    if (!start.defaultPrevented && !start.isComposing && start.key === 'Enter' && !start.repeat)
      heldSearchKeys.add(listingEnterKey(start));
  }
  let composingSearch = false;
  let alive = true;
  let current = false;
  let reading = false;
  let mutating = false;
  let startingTurn = false;
  let submittingApplication: string | null = null;
  let checkingChoices: Promise<boolean> | null = null;
  let choices: AgentChoices = { models: [], accounts: [] };
  let accountRead: 'pending' | 'unavailable' | 'available' = 'pending';
  let snapshot: AgentSnapshot | null = null;
  let savedSearchFeedback: SearchFeedback | null = null;
  let listingInspection: ListingInspection | null = null;
  let retryLocal: Request | null = null;
  let review: ModelReview | null = null;
  let revokeId: string | null = null;
  /** The application whose send was refused until the person says who the employer is not. */
  let askedAboutEmployer: string | null = null;
  let poll: ReturnType<typeof setTimeout> | null = null;
  let instructionEdited = view.instruction !== undefined;
  let uncertainTurn: { id: string; expectedRevision: number; resumed: boolean } | null = null;
  const mailDraft = view.mailDraft ?? { binding: null, accountGeneration: '', recipient: '', subject: '', body: '' };
  view.mailDraft = mailDraft;
  let captured: CapturedFlow | null = view.capturedMail ? { intent: structuredClone(view.capturedMail),
    target: mailTarget(view.capturedMail, goal.id), phase: 'waiting', message: 'Checking the saved session…', basis: null, busy: false } : null;
  delete view.capturedMail;
  let localCapturedReturn: { current: () => Promise<boolean>; restore: (confirmed: boolean, waiting: boolean) => void } | null = null;
  const followupDrafts = new Map<string, { note: string; reminderOn: string }>();
  let sendStorageUnavailable = false;

  function el<K extends keyof HTMLElementTagNameMap>(tag: K, value?: string, style?: string) {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    if (style) node.className = style;
    return node;
  }
  // Keep surviving nodes in place. Replacing a parent would clear browser
  // selections, collapse disclosures and reset textarea scroll positions.
  function reconcileChildren(parent: HTMLElement, nodes: HTMLElement[]) {
    const wanted = new Set(nodes);
    for (const old of Array.from(parent.children)) {
      if (!wanted.has(old as HTMLElement)) old.remove();
    }
    for (const [index, node] of nodes.entries()) {
      const here = parent.children[index];
      if (here !== node) parent.insertBefore(node, here ?? null);
    }
  }
  // Each list owns only its current rows. Match by displayed data so that a
  // changed neighbour alone does not destroy selection in a stable item.
  function listRows<T>(
    list: HTMLElement, key: (value: T) => unknown, render: (value: T) => HTMLElement,
    update?: (row: HTMLElement, value: T) => void,
  ) {
    let previous = new Map<string, HTMLElement[]>();
    return (items: T[]) => {
      const current = new Map<string, HTMLElement[]>();
      const nodes = items.map(item => {
        const id = JSON.stringify(key(item));
        const row = previous.get(id)?.shift() ?? render(item);
        update?.(row, item);
        const bucket = current.get(id) ?? [];
        bucket.push(row);
        current.set(id, bucket);
        return row;
      });
      reconcileChildren(list, nodes);
      previous = current;
    };
  }
  function acceptsInput(control: HTMLElement) {
    return alive && control.isConnected && panel.contains(control) &&
      !control.closest('[hidden], [inert]') && control.getAttribute('aria-disabled') !== 'true';
  }
  function button(label: string, key: string, run: () => void, primary = false, disabled = false) {
    const control = el('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    control.type = 'button';
    control.dataset.agentFocus = key;
    if (disabled) control.setAttribute('aria-disabled', 'true');
    control.addEventListener('click', () => {
      if (acceptsInput(control)) run();
    });
    return control;
  }
  function departure(run: () => void) {
    return (opener: HTMLButtonElement) => {
      if (options.leave) options.leave(run, opener);
      else leaveSession(run);
    };
  }
  function exitButton(label: string, key: string, run: (control: HTMLButtonElement) => void,
    primary = false, disabled = false) {
    const control = button(label, key, () => run(control), primary, disabled);
    control.dataset.agentDeparture = '';
    return control;
  }
  function actions(...buttons: HTMLButtonElement[]) {
    const row = el('div', undefined, 'actions');
    row.append(...buttons);
    return row;
  }
  function section(title: string, id: string, directName = false) {
    const result = el('section', undefined, 'agent-section');
    const headline = el('h2', title);
    headline.id = id;
    headline.tabIndex = -1;
    if (directName) result.setAttribute('aria-label', title);
    else result.setAttribute('aria-labelledby', id);
    result.append(headline);
    return result;
  }
  function field(labelText: string, control: HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement) {
    const box = el('div', undefined, 'field');
    const label = el('label', labelText);
    label.htmlFor = control.id;
    box.append(label, control);
    control.dataset.agentFocus = control.id;
    return box;
  }
  function checkbox(label: string) {
    const wrap = el('label', undefined, 'agent-check');
    const input = el('input');
    input.type = 'checkbox';
    wrap.append(input, doc.createTextNode(label));
    return { wrap, input };
  }
  function facts(pairs: [string, string][]) {
    const list = el('dl', undefined, 'agent-facts');
    for (const [label, value] of pairs) list.append(el('dt', label), el('dd', value));
    return list;
  }

  const panel = el('section', undefined, 'detail agent-session');
  const title = el('h1', 'Agent session');
  title.tabIndex = -1;
  const sessionHeader = el('header', undefined, 'agent-heading');
  sessionHeader.dataset.focusContext = '';
  const identification = el('div');
  identification.append(title, el('p', goal.title, 'intro'));
  sessionHeader.append(identification, actions(
    exitButton('Back to goal', 'back', departure(options.back)),
    button('Go to conversation', 'conversation', () => doc.getElementById('agent-instruction-heading')?.focus()),
  ));
  panel.append(sessionHeader);
  const capturedArea = section('Continue with reviewed Word attachments', 'agent-captured-mail');
  capturedArea.classList.add('agent-captured-mail');
  const capturedIdentity = el('div');
  const capturedStatus = el('p', undefined, 'supporting');
  const capturedCurrent = el('p', undefined, 'supporting');
  const capturedControls = el('div', undefined, 'actions');
  const capturedForm = el('div');
  const returnHelp = el('p', undefined, 'supporting');
  returnHelp.id = 'agent-attachment-return-help';
  returnHelp.hidden = true;
  capturedForm.addEventListener('input', syncCapturedReturn);
  capturedForm.addEventListener('change', syncCapturedReturn);
  capturedArea.append(capturedIdentity, capturedStatus, capturedCurrent, capturedControls, returnHelp, capturedForm);
  if (captured) panel.append(capturedArea);
  const saved = section('Opportunities', 'agent-opportunities', true);
  saved.hidden = true;
  saved.classList.add('agent-saved');
  const position = watchReadingPosition(doc);
  const searchArea = el('div', undefined, 'agent-local-search');
  searchArea.dataset.focusContext = '';
  const terms = el('input');
  terms.id = 'agent-saved-terms';
  terms.value = view.terms ?? '';
  const localSearchHint = 'Title or employer, up to 150 characters. Leave blank for recent listings.';
  const searchProblem = 'Enter search terms of up to 150 characters without control characters.';
  const searchGuide = el('p', localSearchHint, 'hint');
  searchGuide.id = 'agent-saved-hint';
  terms.setAttribute('aria-describedby', searchGuide.id);
  terms.addEventListener('input', () => {
    if (activePersonalPreparation()) { terms.value = view.terms ?? ''; return; }
    view.terms = terms.value;
    if (terms.hasAttribute('aria-invalid') && validSearchTerms(trimUnicodeWhitespace(terms.value))) {
      terms.removeAttribute('aria-invalid');
      searchGuide.textContent = localSearchHint;
      if (status.textContent === searchProblem) setStatus('', true);
    }
  });
  terms.addEventListener('compositionstart', () => { composingSearch = true; });
  terms.addEventListener('compositionend', () => { composingSearch = false; });
  terms.addEventListener('blur', () => { composingSearch = false; });
  terms.addEventListener('keydown', event => {
    if (event.key !== 'Enter' || event.defaultPrevented || event.isComposing || composingSearch || !acceptsInput(terms)) return;
    const key = listingEnterKey(event);
    if (event.repeat || heldSearchKeys.has(key)) {
      event.preventDefault();
      return;
    }
    event.preventDefault();
    heldSearchKeys.add(key);
    if (usable()) runSavedSearch(terms);
  });
  function runSavedSearch(initiator: HTMLElement) {
    if (!usable()) return;
    // The native limit counts Unicode characters after trimming. An HTML
    // maxlength would silently truncate pasted terms at a UTF-16 boundary.
    const query = trimUnicodeWhitespace(terms.value);
    if (!validSearchTerms(query)) {
      terms.setAttribute('aria-invalid', 'true');
      searchGuide.textContent = searchProblem;
      setStatus(searchProblem, true);
      focusWorkspaceControl(terms, searchArea);
      return;
    }
    start({ command: 'update_goal_agent_session', action: { kind: 'search_saved_vacancies', terms: query } }, initiator);
  }
  const searchButton = button('Search saved vacancies', 'search-saved', () => runSavedSearch(searchButton), true, true);
  const sourceOptions = el('div');
  sourceOptions.id = 'agent-search-sources';
  const chooseSource = button('Choose a source', 'choose-source', () => {
    view.choosingSource = !view.choosingSource;
    showSources();
    focusKey(view.choosingSource ? 'source-saved' : 'choose-source');
  });
  chooseSource.setAttribute('aria-controls', sourceOptions.id);
  function showSources() {
    chooseSource.setAttribute('aria-expanded', String(!!view.choosingSource));
    sourceOptions.hidden = !view.choosingSource;
    if (view.choosingSource) sourceOptions.replaceChildren(actions(
      button('Use saved vacancies', 'source-saved', () => focusWorkspaceControl(terms, searchArea)),
      ...(options.verifiedOpenings ? [exitButton('Previously verified openings', 'verified-openings', departure(options.verifiedOpenings))] : []),
      ...(options.verifiedOpeningHistory ? [exitButton('Requirements and evidence for previously verified openings', 'verified-opening-history', departure(options.verifiedOpeningHistory))] : []),
      exitButton('Search online', 'source-online', departure(options.online)),
      exitButton('Open Browser Inbox', 'source-inbox', departure(options.inbox)),
      exitButton('Open Panta search', 'search-panta', departure(options.panta)),
    ));
    else sourceOptions.replaceChildren();
  }
  showSources();

  const savedHeading = el('h3', 'Saved results');
  savedHeading.tabIndex = -1;
  savedHeading.dataset.agentFocus = 'saved-results';
  savedHeading.id = 'agent-saved-results';
  const response = el('div', undefined, 'agent-search-response');
  function resultMessage(tag: 'p' | 'h4') {
    const message = el(tag, undefined, 'agent-search-count');
    message.tabIndex = -1;
    return message;
  }
  let outcome = resultMessage('h4');
  const editSearch = button('Edit search terms', 'edit-saved-search', () => focusWorkspaceControl(terms, searchArea));
  let prior = el('p', undefined, 'agent-search-prior');
  const recoveryActions = el('div', undefined, 'actions');
  const retrySearch = button('Try again', 'retry-saved-search', () => {
    if (savedSearchFeedback?.kind === 'failed' && usable()) {
      const query = savedSearchFeedback.terms;
      // Some platforms leave the earlier result focused on a button click.
      if (doc.activeElement !== retrySearch && doc.getSelection()?.isCollapsed !== false) {
        retrySearch.focus({ preventScroll: true });
      }
      start({ command: 'update_goal_agent_session', action: { kind: 'search_saved_vacancies', terms: query } }, retrySearch);
    }
  });
  const checkSearch = button('Check saved search', 'check-search', () => { void refresh(true); });
  const retrySearchRequest = button('Retry the same local action', 'retry-local', () => {
    if (view.pendingSearch && canRetrySearch()) void performSearch(view.pendingSearch.request);
  });
  let resultTerm = el('p', undefined, 'agent-search-description');
  response.dataset.focusContext = '';
  response.append(savedHeading, outcome, prior, recoveryActions, resultTerm);
  const termsField = field('Search terms for saved vacancies', terms);
  termsField.dataset.focusContext = '';
  const savedJump = openSavedSearch ? el('div', undefined, 'agent-saved-jump') : null;
  let savedJumpBinding: string | null = null;
  let savedJumpInitialRead = true;
  let savedJumpPassiveRead = false;
  let savedJumpConfirmed = false;
  let savedJumpReadEpoch = 0;
  if (savedJump) termsField.append(savedJump);
  searchArea.append(termsField, searchGuide, actions(searchButton, chooseSource), sourceOptions, response);
  const savedItems = el('div', undefined, 'agent-saved-results');
  const matches = el('ol');
  matches.setAttribute('aria-labelledby', savedHeading.id);
  const retained = el('div', undefined, 'agent-retained-vacancy');
  savedItems.append(matches, retained);
  const detail = el('div', undefined, 'agent-listing-detail');
  detail.hidden = true;
  const selectedWork = el('div');
  saved.append(searchArea, savedItems, detail, selectedWork);

  const conversation = section('Instruction and conversation', 'agent-instruction-heading');
  const instruction = el('textarea');
  instruction.id = 'agent-instruction';
  instruction.rows = 3;
  instruction.maxLength = 2000;
  instruction.value = view.instruction ?? '';
  const modelInput = el('select');
  modelInput.id = 'agent-model';
  // Mount the real empty selection before focusing the session. Adding or
  // replacing the selected option later interrupts the title in Orca.
  const noModel = el('option', 'No model selected');
  noModel.value = '';
  modelInput.append(noModel);
  const searchFirst = checkbox('Search saved vacancies before asking the model');
  searchFirst.input.checked = view.searchSavedVacanciesFirst ?? false;
  searchFirst.input.dataset.agentFocus = 'agent-search-first';
  const searchTerms = el('input');
  searchTerms.id = 'agent-model-search-terms';
  searchTerms.maxLength = 300;
  searchTerms.value = view.savedVacancySearchTerms ?? '';
  const searchDetails = el('div');
  const searchHint = el('p', 'Leave the terms blank for recent saved vacancies. Use up to 150 characters.', 'hint');
  searchHint.id = 'agent-model-search-hint';
  searchTerms.setAttribute('aria-describedby', searchHint.id);
  searchDetails.append(field('Search terms', searchTerms), searchHint);
  const includeNote = checkbox('Include the saved session note');
  const includeVacancy = checkbox('Include the selected saved vacancy');
  const optionalContext = el('div');
  optionalContext.append(includeNote.wrap, includeVacancy.wrap);
  const modelHelp = el('p', undefined, 'hint');
  const save = button('Save instruction', 'save-instruction', () => change({ kind: 'save_context', note: instruction.value }));
  const ask = button('Review model request', 'review-model', openModelReview, true);
  conversation.append(
    field('Instruction for this goal', instruction), actions(save),
    field('Model connection', modelInput), modelHelp, searchFirst.wrap, searchDetails, optionalContext,
    actions(ask, exitButton('Open Connections', 'connections', opener => { if (canLeave()) options.connections(opener); })),
  );
  const modelReview = el('div');
  const history = el('div', undefined, 'agent-history');
  const status = el('p', 'Checking the saved session…', 'supporting');
  status.setAttribute('role', 'status');
  const check = button('Check session', 'check-session', () => { void refresh(true); void loadChoices(); });
  const recovery = el('div');
  conversation.append(modelReview, actions(check), status, recovery, history);
  const work = el('div');
  const personalReferences = el('div', undefined, 'agent-personal-references');
  let referenceRegistration: ReturnType<RegisterGoalPacket> | undefined;
  let referenceRevision = 0;
  panel.append(saved, conversation, work, personalReferences);
  host.replaceChildren(panel);
  if (openSavedSearch) {
    saved.hidden = false;
    focusWorkspaceControl(terms, termsField);
  } else title.focus();
  const searchKeys = new AbortController();
  const cancelWarningReveal = watchChangedChoiceWarning(panel, check, status, searchKeys.signal);
  let heldWarningStatus: { message: string; besideSearch: boolean } | undefined;
  doc.addEventListener('selectionchange', () => {
    if (!heldWarningStatus || readingMessage(status)) return;
    const { message, besideSearch } = heldWarningStatus;
    heldWarningStatus = undefined;
    setStatus(message, besideSearch);
  }, { signal: searchKeys.signal });
  const keyOptions = { capture: true, signal: searchKeys.signal };
  const heldHistoryEvents = new WeakSet<Event>();
  let historyPress = options.historyReturnPress;
  if (historyPress) {
    // Native Return activates Back on keydown. Its repeats belong to the old
    // control until release, even if the new source action has taken focus.
    doc.addEventListener('keydown', event => {
      const press = historyPress;
      if (!press || event.isComposing) return;
      const target = event.target;
      const returning = target === doc.activeElement && (target === title ||
        target instanceof HTMLButtonElement && panel.contains(target) && target.dataset.agentFocus === 'verified-opening-history');
      if (isListingEnterModifier(event)) {
        press.modifierChanged = true;
        if (returning) heldHistoryEvents.add(event);
        return;
      }
      if (event.key !== 'Enter' || listingEnterKey(event) !== listingEnterKey(press.start)) return;
      if (press.start.defaultPrevented || !event.repeat && !press.modifierChanged) { historyPress = undefined; return; }
      if (returning) { event.preventDefault(); heldHistoryEvents.add(event); }
    }, keyOptions);
    doc.addEventListener('keyup', event => {
      if (!historyPress) return;
      if (event.key === 'Enter' && listingEnterKey(event) === listingEnterKey(historyPress.start)) historyPress = undefined;
      else if (isListingEnterModifier(event)) historyPress.modifierChanged = true;
    }, keyOptions);
    doc.defaultView?.addEventListener('blur', () => { historyPress = undefined; }, { signal: searchKeys.signal });
    doc.addEventListener('visibilitychange', () => { if (doc.hidden) historyPress = undefined; }, keyOptions);
  }
  // The source choices become visible with the session read. A reader who
  // acts before that read returns owns the new focus, even if it comes back here.
  let cancelHistoryReturn: (() => void) | undefined;
  if (view.returnFocus === 'verified-opening-history') {
    const visit = new AbortController();
    const input = { capture: true, signal: visit.signal };
    const cancel = () => {
      visit.abort();
      if (view.returnFocus === 'verified-opening-history') delete view.returnFocus;
      cancelHistoryReturn = undefined;
    };
    cancelHistoryReturn = cancel;
    for (const kind of ['focusin', 'pointerdown', 'input']) doc.addEventListener(kind, cancel, input);
    doc.addEventListener('keydown', event => { if (!heldHistoryEvents.has(event)) cancel(); }, input);
    doc.addEventListener('selectionchange', () => { if (doc.getSelection()?.isCollapsed === false) cancel(); }, input);
    doc.defaultView?.addEventListener('wheel', cancel, { ...input, passive: true });
    doc.defaultView?.addEventListener('touchmove', cancel, { ...input, passive: true });
    doc.defaultView?.addEventListener('blur', cancel, input);
  }

  const retryPresses = new Map<string, ListingEnterPress>();
  const heldRetryEvents = new WeakSet<Event>();
  function observeRetryModifier(event: KeyboardEvent) {
    if (isListingEnterModifier(event)) {
      for (const press of retryPresses.values()) press.modifierChanged = true;
    }
  }
  // The actual opening key, or a search from the input, belongs to its
  // original press until release, even if a modifier resets repeat in WebKit.
  // Retry has its existing separate press owner for the result controls.
  doc.addEventListener('keydown', event => {
    if (event.isComposing || (event.target === terms && composingSearch)) return;
    if (event.key !== 'Enter') { observeRetryModifier(event); return; }
    const key = listingEnterKey(event);
    const press = retryPresses.get(key);
    const held = press && !press.start.defaultPrevented && (event.repeat || press.modifierChanged);
    if (!held) retryPresses.delete(key);
    const target = event.target;
    if (!(target instanceof HTMLElement) || target !== doc.activeElement) return;
    if ((heldSearchKeys.has(key) && panel.contains(target)) ||
      (held && (target === terms || target === searchButton || target === outcome ||
        recoveryActions.contains(target) || savedItems.contains(target)))) {
      event.preventDefault();
      heldRetryEvents.add(event);
    } else if (target === retrySearch && !event.repeat && !event.defaultPrevented && acceptsInput(retrySearch)) {
      retryPresses.set(key, { start: event, modifierChanged: false });
    } else if (listingInspection?.browserPersonal && (detail.contains(target) ||
      localCapturedReturn !== null && capturedArea.contains(target) ||
      target.dataset.agentFocus === 'return-listing-application') &&
      target instanceof HTMLButtonElement && !target.disabled && !event.repeat &&
      !event.defaultPrevented && acceptsInput(target)) {
      // A personal editor can return through the detail to its original
      // result before the original activation key has been released.
      heldSearchKeys.add(key);
    }
  }, keyOptions);
  doc.addEventListener('keyup', event => {
    if (event.key === 'Enter') {
      const key = listingEnterKey(event);
      retryPresses.delete(key);
      heldSearchKeys.delete(key);
    } else observeRetryModifier(event);
  }, keyOptions);
  function releaseSearchKeys() {
    retryPresses.clear();
    heldSearchKeys.clear();
    composingSearch = false;
  }
  doc.defaultView?.addEventListener('blur', releaseSearchKeys, { signal: searchKeys.signal });
  doc.addEventListener('visibilitychange', () => { if (doc.hidden) releaseSearchKeys(); }, keyOptions);

  instruction.addEventListener('input', () => {
    instructionEdited = true;
    view.instruction = instruction.value;
    invalidateReview();
  });
  for (const control of [modelInput, includeNote.input, includeVacancy.input]) {
    control.addEventListener('change', () => { invalidateReview(); refreshControls(); });
  }
  searchFirst.input.addEventListener('change', () => {
    view.searchSavedVacanciesFirst = searchFirst.input.checked;
    invalidateReview();
    refreshControls();
  });
  searchTerms.addEventListener('input', () => {
    view.savedVacancySearchTerms = searchTerms.value;
    invalidateReview();
  });
  refreshControls();

  function invalidateReview() {
    if (!review) return;
    if (modelReview.contains(doc.activeElement)) ask.focus();
    review = null;
    modelReview.replaceChildren();
    setStatus('Model request changed. Review it again before asking.');
  }
  function setStatus(message: string, besideSearch = false) {
    // Search feedback is visible beside the query. This single live region
    // announces it in the same sequence as the rest of the session.
    heldWarningStatus = undefined;
    if (status.textContent === message && status.classList.contains('visually-hidden') === besideSearch) return;
    cancelWarningReveal();
    if ((message === changedBrowserChoiceWarning || status.textContent === changedBrowserChoiceWarning)
        && readingMessage(status)) {
      heldWarningStatus = { message, besideSearch };
      return;
    }
    status.classList.toggle('visually-hidden', besideSearch);
    if (status.textContent !== message) status.textContent = message;
  }
  function block(control: HTMLElement, disabled: boolean) {
    if (disabled) control.setAttribute('aria-disabled', 'true');
    else control.removeAttribute('aria-disabled');
  }
  function activePersonalPreparation() {
    return !!(listingInspection?.browserPersonal && listingInspection.preparation);
  }
  function sessionUsable() {
    return alive && current && snapshot !== null && !mutating && retryLocal === null && !view.pendingSearch && !captured?.busy &&
      captured?.phase !== 'uncertain-use' && captured?.phase !== 'uncertain-review';
  }
  function usable() {
    return !activePersonalPreparation() && sessionUsable();
  }
  function capturedUsable() {
    return sessionUsable() && (!activePersonalPreparation() || localCapturedReturn !== null);
  }
  function canStopTurn(id: string) {
    return sessionUsable() && snapshot?.turns.some(turn => turn.id === id && turn.status === 'running') === true;
  }
  function savedJumpResults() {
    if (!savedJump || !savedJumpConfirmed || !usable() || snapshot?.goalId !== goal.id || listingInspection
      || savedSearchFeedback?.kind === 'failed' || savedSearchFeedback?.kind === 'unconfirmed'
      || savedSearchFeedback?.kind === 'loading') return null;
    const rows = snapshot.vacancies.slice(0, 20);
    if (!rows.length || matches.closest('[hidden], [inert]') || matches.children.length !== rows.length
      || !rows.every((item, index) => {
        const entry = displayed[index];
        return entry && entry.row === matches.children[index] && !entry.row.hidden
          && entry.record.parentElement === entry.row && sameSummary(item, entry.item);
      })) return null;
    return { rows, binding: JSON.stringify([snapshot.revision, rows]) };
  }

  function updateSavedJump() {
    const slot = savedJump;
    if (!slot) return;
    const available = savedJumpResults();
    const existing = slot.querySelector('button');
    if (reading && savedJumpPassiveRead && existing && available?.binding === savedJumpBinding) {
      block(existing, true);
      return;
    }
    const binding = reading ? null : available?.binding ?? null;
    const keepFocus = existing !== null && doc.activeElement === existing;
    slot.hidden = binding === null && (!savedJumpInitialRead || listingInspection !== null);
    if (binding === savedJumpBinding) {
      if (existing && binding !== null) block(existing, false);
      return;
    }
    savedJumpBinding = binding;
    if (!available || binding === null) {
      slot.replaceChildren();
      if (keepFocus && acceptsInput(terms)) focusWithoutMovingReadingPosition(terms);
      return;
    }
    const label = available.rows.length === 1 ? 'View 1 saved result'
      : `View ${available.rows.length} saved results`;
    const control = el('button', label, 'button button-secondary');
    control.type = 'button';
    control.dataset.agentFocus = 'view-saved-results';
    let pointer: { x: number; y: number; moved: boolean; epoch: number } | null = null;
    let keyEpoch: number | null = null;
    control.addEventListener('pointerdown', event => {
      pointer = event.button === 0 && event.isPrimary !== false
        ? { x: event.clientX, y: event.clientY, moved: false, epoch: savedJumpReadEpoch } : null;
    });
    control.addEventListener('pointermove', event => {
      if (pointer && Math.hypot(event.clientX - pointer.x, event.clientY - pointer.y) > 5) pointer.moved = true;
    });
    const cancelPointer = () => { if (pointer) pointer.moved = true; };
    control.addEventListener('pointercancel', cancelPointer);
    control.addEventListener('pointerleave', cancelPointer);
    control.addEventListener('keydown', event => {
      pointer = null;
      if (event.key !== 'Enter' && event.key !== ' ') return;
      if (!event.repeat) keyEpoch = savedJumpReadEpoch;
      if (reading || event.repeat || (event.key === 'Enter' && heldSearchKeys.has(listingEnterKey(event)))) event.preventDefault();
    });
    control.addEventListener('click', event => {
      const obsoletePress = event.detail > 0 ? pointer && (pointer.moved || pointer.epoch !== savedJumpReadEpoch)
        : keyEpoch !== null && keyEpoch !== savedJumpReadEpoch;
      pointer = null;
      keyEpoch = null;
      if (reading || obsoletePress || doc.getSelection()?.isCollapsed === false || !acceptsInput(control)
        || slot.firstElementChild !== control || (event.detail === 0 && heldSearchKeys.size > 0)) return;
      if (savedJumpResults()?.binding !== binding) return;
      const first = displayed[0];
      first.title.tabIndex = -1;
      focusWorkspaceControl(first.title, first.employer);
    });
    slot.replaceChildren(control);
    if (keepFocus) focusWithoutMovingReadingPosition(control);
  }

  function canRetrySearch() {
    return !activePersonalPreparation() && current && !mutating && !reading && savedSearchFeedback?.kind === 'unconfirmed'
      && savedSearchFeedback.checked && view.pendingSearch?.request.expectedRevision === snapshot?.revision;
  }
  function selected(state = snapshot) { return state?.context.selectedVacancy ?? null; }
  function hasRunningTurn() { return snapshot?.turns.some(turn => turn.status === 'running') === true; }
  function canResumeTurn() { return usable() && !startingTurn && uncertainTurn === null && !hasRunningTurn(); }
  function preserveFocus(place: HTMLElement, draw: () => void, fallback?: HTMLElement) {
    const active = doc.activeElement;
    const key = active instanceof HTMLElement && place.contains(active) ? active.dataset.agentFocus : undefined;
    const fallbackKey = active instanceof HTMLElement ? active.dataset.agentFallback : undefined;
    const caret = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement
      ? [active.selectionStart, active.selectionEnd, active.selectionDirection] as const : null;
    draw();
    if (!key || (active && place.contains(active) && doc.activeElement === active)) return;
    const choices = Array.from(place.querySelectorAll<HTMLElement>('[data-agent-focus]'));
    const next = choices.find(node => node.dataset.agentFocus === key)
      ?? (fallbackKey ? choices.find(node => node.dataset.agentFocus === fallbackKey) : undefined);
    (next ?? fallback)?.focus();
    if (caret?.[0] != null && caret[1] !== null && (next instanceof HTMLInputElement || next instanceof HTMLTextAreaElement)) {
      next.setSelectionRange(caret[0], caret[1], caret[2] ?? undefined);
    }
  }
  function modelSelection() { return choices.models.find(model => model.generation === modelInput.value) ?? null; }
  function refreshControls(refreshJump = true) {
    if (refreshJump) updateSavedJump();
    block(save, !usable());
    block(ask, !usable() || startingTurn || uncertainTurn !== null || hasRunningTurn() || !modelSelection());
    block(check, reading);
    block(checkSearch, reading || mutating);
    block(retrySearchRequest, !canRetrySearch());
    searchDetails.hidden = !searchFirst.input.checked;
    optionalContext.hidden = searchFirst.input.checked;
    includeNote.input.disabled = searchFirst.input.checked || !snapshot?.context.note;
    includeVacancy.input.disabled = searchFirst.input.checked || !selected();
  }

  function apply(next: AgentSnapshot) {
    if (next.goalId !== goal.id || (snapshot && next.revision < snapshot.revision)) return false;
    const previous = snapshot;
    const changed = !previous || next.revision > previous.revision || packetViewKey(next) !== packetViewKey(previous) ||
      String(next.runningSends) !== String(previous.runningSends) ||
      next.turns.some(item => previous.turns.find(turn => turn.id === item.id)?.status !== item.status) ||
      next.applications.some(item => previous.applications.find(app => app.id === item.id)?.status !== item.status);
    snapshot = next;
    current = true;
    savedJumpConfirmed = true;
    if (!changed) return false;
    if (savedSearchFeedback && 'revision' in savedSearchFeedback && next.revision !== savedSearchFeedback.revision) {
      // Neither a model search nor another writer supplies our submitted query.
      savedSearchFeedback = null;
    }
    invalidateReview();
    if (!instructionEdited && instruction.value !== next.context.note) instruction.value = next.context.note;
    if (uncertainTurn && next.revision > uncertainTurn.expectedRevision) {
      const turn = next.turns.find(item => item.id === uncertainTurn?.id);
      if (turn && (!uncertainTurn.resumed || turn.status === 'running')) uncertainTurn = null;
    }
    return true;
  }
  function fenceKey(applicationId: string) { return 'goal-agent-send.' + goal.id + '.' + applicationId; }
  function fenced(applicationId: string) {
    try {
      const storage = doc.defaultView?.localStorage;
      if (!storage) throw new Error('Missing delivery guard storage');
      return storage.getItem(fenceKey(applicationId)) !== null;
    } catch { sendStorageUnavailable = true; return true; }
  }
  function writeFence(applicationId: string, value: string | null) {
    try {
      const storage = doc.defaultView?.localStorage;
      if (!storage) throw new Error('Missing delivery guard storage');
      const key = fenceKey(applicationId);
      if (value === null) storage.removeItem(key);
      else storage.setItem(key, value);
      return storage.getItem(key) === value;
    } catch { sendStorageUnavailable = true; return false; }
  }
  function settleFences(next: AgentSnapshot) {
    if (sendStorageUnavailable) return;
    for (const item of next.applications) {
      // Approved with no send running means that nothing was claimed.
      const unclaimed = item.status === 'approved' && submittingApplication !== item.id &&
        next.runningSends !== undefined && !next.runningSends.includes(item.id);
      if ((unclaimed || ['revoked', 'sending', 'sent', 'not_sent', 'uncertain'].includes(item.status)) && fenced(item.id)) {
        writeFence(item.id, null);
      }
    }
  }
  function scheduleRead() {
    if (!alive || poll !== null || !(startingTurn || hasRunningTurn())) return;
    poll = setTimeout(() => { poll = null; void refresh(false); }, 1000);
  }
  async function loadChoices() {
    if (checkingChoices) return checkingChoices;
    checkingChoices = readCurrentChoices();
    try { return await checkingChoices; } finally { checkingChoices = null; }
  }
  async function readCurrentChoices() {
    let next;
    try { next = await options.readChoices(goal.id); } catch { next = null; }
    if (!alive) return false;
    const previous = modelSelection();
    choices = next ?? { models: [], accounts: [] };
    accountRead = next === null ? 'unavailable' : 'available';
    const keep = previous && choices.models.some(model => model.generation === previous.generation && model.id === previous.id);
    if (!keep && modelInput.value !== '') modelInput.value = '';
    const entries = new Map(Array.from(modelInput.options, entry => [entry.value, entry]));
    const modelOptions = choices.models.map(model => {
      const label = model.label + ' · ' + model.destination;
      const entry = entries.get(model.generation) ?? el('option');
      if (entry.textContent !== label) entry.textContent = label;
      if (entry.value !== model.generation) entry.value = model.generation;
      return entry;
    });
    reconcileChildren(modelInput, [noModel, ...modelOptions]);
    if (keep && modelInput.value !== previous.generation) modelInput.value = previous.generation;
    if (previous && !modelSelection()) invalidateReview();
    modelHelp.textContent = next === null
      ? 'Kareero could not check Connections. Manual tools are available.'
      : choices.models.length ? 'Choose a connection before reviewing your request.' : 'Manual tools are available. Open Connections to check setup.';
    draw();
    return next !== null;
  }
  async function refresh(interactive: boolean, settleArrival = true) {
    if (reading || !alive) return false;
    const waiting = view.pendingSearch;
    // A passive poll or a check already in progress cannot clear a later loss.
    const checkingSearch = interactive && !mutating && waiting && savedSearchFeedback?.kind === 'unconfirmed'
      ? savedSearchFeedback : null;
    if (checkingSearch) {
      const message = 'Checking the saved search…';
      savedSearchFeedback = { ...checkingSearch, message, checked: false };
      setStatus(message, true);
    }
    reading = true;
    savedJumpPassiveRead = !interactive;
    savedJumpReadEpoch++;
    if (checkingSearch) {
      const restore = rememberVisiblePassage();
      drawSavedResults();
      restore?.();
    }
    refreshControls();
    let result: AgentResult;
    try { result = await adapter.read(goal.id); } catch { result = { ok: false, code: 'unavailable' }; }
    reading = false;
    savedJumpInitialRead = false;
    savedJumpPassiveRead = false;
    if (!alive) return false;
    const wasCurrent = current;
    const initial = snapshot === null;
    const recovery = savedSearchFeedback?.kind === 'unconfirmed' ? savedSearchFeedback : null;
    const sameCheck = checkingSearch && waiting === view.pendingSearch && recovery;
    const received = result.ok && result.value.goalId === goal.id ? result.value : null;
    const outdated = received && received.revision < Math.max(snapshot?.revision ?? 0,
      view.pendingSearch?.request.expectedRevision ?? 0);
    savedJumpConfirmed = Boolean(received && !outdated);
    if (received && !outdated) {
      const previousMatches = snapshot?.vacancies.slice(0, 20) ?? [];
      const currentMatches = received.vacancies.slice(0, 20);
      const savedMatchesChanged = openSavedSearch && (previousMatches.length !== currentMatches.length ||
        !previousMatches.every((item, index) => sameSummary(item, currentMatches[index])));
      const previousReplies = snapshot?.reportedReplies;
      const changed = apply(received);
      const replyProjectionChanged = JSON.stringify(previousReplies) !== JSON.stringify(received.reportedReplies);
      const newer = view.pendingSearch && received.revision > view.pendingSearch.request.expectedRevision;
      if (current && snapshot) settleFences(snapshot);
      if (recovery && newer) {
        delete view.pendingSearch;
        savedSearchFeedback = null;
        setStatus('The session changed. Review the current results before searching again.');
      } else if (sameCheck) {
        const message = 'Saved session checked. You can retry the same local action.';
        savedSearchFeedback = { ...sameCheck, message, checked: true };
        setStatus(message, true);
      } else if (savedSearchFeedback?.kind === 'failed' && savedSearchFeedback.checkFirst && interactive) {
        savedSearchFeedback = null;
        setStatus('Saved session checked. Review the current results before searching again.');
      } else if (!recovery && (interactive || initial)) {
        setStatus(retryLocal ? 'Saved session checked. You can retry the same local action.' : 'Saved session checked.');
      }
      if (changed || savedMatchesChanged || interactive || !wasCurrent || newer) draw();
      // The native reply projection can become unavailable or recover without
      // changing the session revision. Repaint its own retained panels without
      // invalidating a model review, the search or an unrelated live draft.
      else if (replyProjectionChanged) replyHistory.render(received);
      if (settleArrival && view.handback && usable() && !captured) {
        const action = view.handback;
        delete view.handback;
        change(action);
      }
    } else if (sameCheck || (!outdated && (!recovery || initial))) {
      if (!outdated) current = false;
      if (sameCheck) {
        const message = 'Could not check the saved search. Check again before retrying.';
        savedSearchFeedback = { ...sameCheck, message, checked: false };
        setStatus(message, true);
      } else if (interactive || !snapshot || wasCurrent) setStatus(failure.unavailable);
      draw();
    }
    refreshControls();
    scheduleRead();
    if (settleArrival && captured?.phase === 'waiting' && !captured.busy) beginCaptured();
    return received !== null && !outdated;
  }

  function mailBinding(choice: AgentVacancy | null, operation: string | null, version: number | null) {
    return JSON.stringify([goal.id, choice?.id, choice?.provider, choice?.title, choice?.employer, choice?.observedAt, operation, version]);
  }
  function currentMailBinding(state: AgentSnapshot) {
    if (view.campaignMail) return JSON.stringify([goal.id, view.campaignMail.packet]);
    const choice = selected(state);
    const packet = state.packet?.vacancyId === choice?.id ? state.packet : null;
    return mailBinding(choice, packet?.operationId ?? null, packet?.version ?? null);
  }
  function requestedMailBinding() {
    const saved = captured?.intent.review.packet;
    return saved ? mailBinding(captured!.target, saved.operation.operationId, saved.version) : null;
  }
  let mailEdits = new AbortController();
  function noteMailEdit() {
    const previous = mailEdits;
    mailEdits = new AbortController();
    previous.abort();
  }
  function dirtyMail() { return !!(mailDraft.recipient || mailDraft.subject || mailDraft.body || mailDraft.accountGeneration); }
  function clearMail() {
    noteMailEdit();
    Object.assign(mailDraft, { binding: null, accountGeneration: '', recipient: '', subject: '', body: '' });
  }
  function canLeave(from?: Element | null) {
    // A way to apply, pressed on the packet page of a listing, leaves that page: it asks about its own edits.
    const waysButton = !!from?.matches('[data-way]') && !!listingInspection?.preparation?.editor.contains(from);
    // An assessment with nothing entered, such as one still being read, can be left.
    if (activePersonalPreparation() && !listingInspection!.preparation!.nothingEntered?.() && !waysButton) {
      const message = 'Return from the current application or assessment before leaving this session.';
      listingInspection!.message.textContent = message;
      setStatus(message, true);
      return false;
    }
    if (!replyHistory.canLeave()) return false;
    const held = captured?.busy || captured?.phase === 'uncertain-use' || captured?.phase === 'uncertain-review';
    // Any child tool can be followed by Today or Settings. Keep the sole
    // in-memory draft here until the person clears it or reviews its message.
    if (!held && !dirtyMail()) return true;
    const message = held ? 'Resolve the current document or application check before leaving.' :
      captured && mailDraft.binding !== requestedMailBinding() ?
        'An unfinished application is held in Applications. Read or clear that draft before leaving this session.' :
        'Clear or finish your application draft before leaving this session.';
    if (captured) {
      captured.message = message;
      updateText(capturedStatus, message);
    }
    setStatus(message, !!captured);
    return false;
  }
  function leaveSession(run: () => void) {
    if (canLeave()) run();
  }
  function returnToCapturedDocuments(opener: HTMLButtonElement) {
    const flow = captured;
    if (!flow) return;
    if (localCapturedReturn) {
      if (flow.busy || flow.phase === 'uncertain-use' || flow.phase === 'uncertain-review' ||
          (dirtyMail() && mailDraft.binding === requestedMailBinding())) return;
      void returnToLocalCapturedDocuments();
      return;
    }
    if (!canLeave()) return;
    const signal = mailEdits.signal;
    const phase = flow.phase;
    const basis = capturedBasis();
    const review = structuredClone(flow.intent.review);
    const packet = current && snapshot && flow.target && sameVacancy(selected(snapshot), flow.target) &&
      snapshot.packet?.vacancyId === flow.target.id ? structuredClone(snapshot.packet) : null;
    const stillCurrent = () => !signal.aborted && captured === flow && !localCapturedReturn && flow.phase === phase &&
      !doc.hidden && acceptsInput(opener) && capturedControls.contains(opener) && capturedBasis() === basis &&
      sameCapturedAttachments(review, flow.intent.review) && canLeave();
    const verify = async () => {
      if (!stillCurrent()) return false;
      try {
        const fresh = await readCapturedAttachments(review.packet);
        if (!stillCurrent()) return false;
        if (basis && sameCapturedAttachments(review, fresh)) {
          const latest = await adapter.read(goal.id);
          if (!stillCurrent()) return false;
          if (latest.ok && capturedBasis(latest.value) === basis) return true;
        }
      } catch {
        if (!stillCurrent()) return false;
      }
      capturedNotice('The saved Word attachments could not be verified. Your application is still here.');
      return false;
    };
    const enter = () => {
      if (!stillCurrent()) return;
      if (options.returnCapturedMail) options.returnCapturedMail(packet);
      else options.back();
    };
    if (options.leave) options.leave(enter, opener, { signal, current: stillCurrent, verify });
    else leaveSession(enter);
  }
  function capturedReturnButton(label: string, key: string, disabled: boolean) {
    if (!localCapturedReturn) return exitButton(label, key, returnToCapturedDocuments, false, disabled);
    const control = button(label, key, () => returnToCapturedDocuments(control), false, disabled);
    return control;
  }
  async function returnToLocalCapturedDocuments() {
    const owner = localCapturedReturn;
    const flow = captured;
    if (!owner || !flow) return;
    flow.busy = true;
    const waiting = capturedArea.contains(doc.activeElement);
    capturedNotice('Checking the saved documents before returning…');
    draw();
    const active = doc.activeElement;
    const reading = position.capture();
    const confirmed = await freshCaptured();
    if (!alive || owner !== localCapturedReturn || captured !== flow) return;
    // The form stays editable while the two original files are checked.
    // A draft started during that wait owns the session just like an older one.
    if (dirtyMail() && mailDraft.binding === requestedMailBinding()) {
      flow.busy = false;
      capturedNotice('Your message is still open. Finish or clear the draft before returning.');
      draw();
      return;
    }
    const stayed = waiting && active === doc.activeElement && reading();
    captured = null;
    localCapturedReturn = null;
    capturedArea.remove();
    capturedIdentity.replaceChildren();
    capturedStatus.replaceChildren();
    capturedCurrent.replaceChildren();
    capturedControls.replaceChildren();
    capturedForm.replaceChildren();
    capturedControlKey = capturedFormKey = '';
    owner.restore(confirmed, stayed);
    draw();
  }

  function capturedBasis(state = current ? snapshot : null) {
    return state ? JSON.stringify([state.goalId, state.revision, state.context.selectedVacancyId,
      state.context.selectedVacancy, state.packet, state.assessment]) : null;
  }
  function exactCaptured() {
    return !!(captured?.target && current && snapshot && !view.campaignMail &&
      matchingCapturedPacket(snapshot, captured.target, captured.intent.review));
  }
  function captureConflict(): string | null {
    if (!captured?.target || !current || !snapshot) return 'Could not confirm the requested Browser listing and the saved session.';
    if (captured.intent.origin === 'agent' && !sameVacancy(selected(snapshot), captured.target))
      return 'The Browser listing selected in Agent changed. Return to the documents to choose again.';
    if (view.campaignMail) return 'A Campaign or Panta packet is already chosen for mail. Return and resolve that choice first.';
    if (dirtyMail() && mailDraft.binding !== requestedMailBinding())
      return 'An unfinished application is held for other materials. Return and resolve that mail draft first.';
    if (snapshot.packet?.draft) return 'There is an unsaved packet draft. Return to the documents and resolve it first.';
    if (retryLocal || view.pendingSearch || view.handback || mutating || startingTurn || uncertainTurn || hasRunningTurn())
      return 'There is another unfinished session action. Resolve it before choosing these documents.';
    if (snapshot.context.selectedVacancyId === captured.target.id && !sameVacancy(selected(snapshot), captured.target))
      return 'The selected Browser listing no longer matches the saved capture.';
    return null;
  }
  function capturedNotice(message: string) {
    if (!captured) return;
    captured.message = message;
    updateText(capturedStatus, message);
    setStatus(message, true);
  }
  function stopCaptured(message: string) {
    if (!captured) return;
    captured.busy = false;
    captured.phase = 'blocked';
    capturedNotice(message);
    draw();
  }
  function beginCaptured() {
    if (!captured || captured.phase !== 'waiting') return;
    const conflict = captureConflict();
    if (conflict) { stopCaptured(conflict); return; }
    captured.basis = capturedBasis();
    captured.phase = 'offer';
    if (exactCaptured()) void useCaptured(false);
    else {
      capturedNotice('Choose these reviewed documents before composing mail. Switching a vacancy replaces its current selection, assessment and packet.');
      draw();
    }
  }
  async function freshCaptured() {
    if (!captured) return false;
    const flow = captured, owner = localCapturedReturn;
    try {
      if (owner && !await owner.current()) return false;
      const fresh = await readCapturedAttachments(flow.intent.review.packet);
      return alive && captured === flow && localCapturedReturn === owner && sameCapturedAttachments(flow.intent.review, fresh);
    } catch { return false; }
  }
  async function sameCurrentCapturedBasis(basis: string | null) {
    if (!basis || reading || !alive) return false;
    const accepted = await refresh(false);
    const owner = localCapturedReturn;
    return accepted && alive && (!owner || await owner.current()) && localCapturedReturn === owner && basis === capturedBasis();
  }
  function readyCaptured() {
    if (!captured) return;
    captured.busy = false;
    captured.phase = 'ready';
    capturedNotice('The selected Browser documents match the reviewed Word attachments.');
    draw();
  }
  async function useCaptured(confirmed: boolean) {
    if (!captured?.target || !snapshot || captured.phase !== 'offer' || captured.busy || !capturedUsable() ||
      captured.basis !== capturedBasis() || captureConflict()) return;
    const basis = captured.basis, revision = snapshot.revision;
    const target = captured.target;
    captured.busy = true;
    capturedNotice('Checking the saved Word attachments…');
    draw();
    const fresh = await freshCaptured();
    const sameBasis = fresh && await sameCurrentCapturedBasis(basis);
    if (!alive) return;
    if (!sameBasis || captureConflict()) {
      stopCaptured('The saved documents or session changed during the check. Return to the documents and compare again.'); return;
    }
    if (exactCaptured()) { readyCaptured(); return; }
    if (!confirmed) { stopCaptured('The selected packet no longer matches. Return to the saved documents and choose again.'); return; }
    capturedNotice('Selecting the reviewed documents…');
    const result = await updateSession({ requestId: options.makeId(), expectedRevision: revision, mutation: {
      command: 'update_goal_agent_session', action: { kind: 'use_reviewed_packet', vacancyId: target.id,
        packetOperationId: captured.intent.review.packet.operation.operationId },
    } });
    if (!alive) return;
    if (result.ok && result.value.goalId === goal.id && result.value.revision === revision + 1 &&
      result.value.revision >= (snapshot?.revision ?? 0) && matchingCapturedPacket(result.value, target, captured.intent.review)) {
      apply(result.value);
      readyCaptured();
    } else {
      if (result.ok && result.value.goalId === goal.id) apply(result.value);
      if (!result.ok && !['unconfirmed', 'stale_revision', 'request_conflict'].includes(result.code)) {
        stopCaptured(refusalText(result)); return;
      }
      current = false;
      captured.busy = false;
      captured.phase = 'uncertain-use';
      capturedNotice('Could not confirm the document selection. Check the saved session before continuing.');
      draw();
    }
  }
  function confirmedApplication(attempt: CapturedReviewAttempt) {
    if (!captured?.target || !snapshot) return false;
    const target = captured.target, expected = captured.intent.review;
    const additions = snapshot.applications.filter(item => !attempt.existing.includes(item.id));
    return additions.length === 1 && matchingCapturedApplication(additions[0], target, expected, attempt.action, attempt.account);
  }
  function sameMailFields(action: MailReviewAction) {
    return mailDraft.binding === requestedMailBinding() && mailDraft.accountGeneration === action.accountGeneration &&
      mailDraft.recipient.trim() === action.recipient && mailDraft.subject === action.subject && mailDraft.body === action.body;
  }
  function finishCapturedReview(attempt: CapturedReviewAttempt) {
    if (!captured) return;
    captured.busy = false;
    captured.phase = 'reviewed';
    if (sameMailFields(attempt.action)) { clearMail(); capturedNotice('The application review is confirmed with the two Word attachments.'); }
    else capturedNotice('The earlier application review is confirmed. Your newer mail text remains a draft.');
    draw();
  }
  async function reviewCaptured(action: MailReviewAction, account: AgentAccountChoice) {
    if (!captured?.target || !snapshot || captured.busy || captured.phase !== 'ready' || !capturedUsable() || !exactCaptured()) return;
    const basis = capturedBasis();
    const attempt = { action, account: structuredClone(account), existing: snapshot.applications.map(item => item.id), revision: snapshot.revision };
    captured.busy = true;
    capturedNotice('Rechecking the two Word attachments before reviewing the application…');
    draw();
    const fresh = await freshCaptured();
    if (!alive) return;
    const accountsChecked = await loadChoices();
    const sameBasis = fresh && await sameCurrentCapturedBasis(basis);
    if (!alive) return;
    if (!sameBasis || !exactCaptured()) {
      stopCaptured('The selected documents or session changed. No application was reviewed. Return to the saved documents to compare again.'); return;
    }
    if (!accountsChecked || checkingChoices || !sameMailFields(action) ||
      !choices.accounts.some(item => item.id === account.id && item.generation === account.generation && item.label === account.label)) {
      captured.busy = false;
      capturedNotice('The account or email fields changed during the check. Review the current fields before continuing.');
      draw(); return;
    }
    captured.attempt = attempt;
    capturedNotice('Recording the local application review…');
    const result = await updateSession({ requestId: options.makeId(), expectedRevision: attempt.revision,
      mutation: { command: 'update_goal_agent_session', action } });
    if (!alive) return;
    if (result.ok && result.value.goalId === goal.id && result.value.revision >= (snapshot?.revision ?? 0)) {
      apply(result.value);
      if (result.value.revision === attempt.revision + 1 && exactCaptured() && confirmedApplication(attempt)) {
        finishCapturedReview(attempt); return;
      }
    }
    captured.busy = false;
    if (!result.ok && !['unconfirmed', 'stale_revision', 'request_conflict'].includes(result.code)) {
      capturedNotice(refusalText(result, true));
      captured.attempt = undefined;
      draw(); return;
    }
    current = false;
    captured.phase = 'uncertain-review';
    capturedNotice('Could not confirm the application review. Check the saved session before continuing.');
    draw();
  }
  async function checkCaptured() {
    if (!captured || captured.busy || (captured.phase !== 'uncertain-use' && captured.phase !== 'uncertain-review')) return;
    const previous = captured.phase;
    captured.busy = true;
    capturedNotice('Checking the original document or application choice…');
    draw();
    const accepted = await refresh(true);
    if (!alive) return;
    if (!accepted || !current) {
      captured.busy = false;
      capturedNotice('Could not check the saved session. Check again before continuing.'); draw(); return;
    }
    const basis = capturedBasis();
    const fresh = await freshCaptured();
    const sameBasis = fresh && await sameCurrentCapturedBasis(basis);
    if (!alive) return;
    if (!sameBasis || !exactCaptured()) {
      stopCaptured('The requested documents could not be confirmed. Return to the saved documents and make a fresh choice.'); return;
    }
    if (previous === 'uncertain-use') { readyCaptured(); return; }
    if (captured.attempt && confirmedApplication(captured.attempt)) { finishCapturedReview(captured.attempt); return; }
    stopCaptured('The original application review could not be confirmed. Return to the documents before making another choice.');
  }

  function change(action: AgentAction) {
    start({ command: 'update_goal_agent_session', action });
  }
  function start(mutation: AgentMutation, searchControl?: HTMLElement) {
    const stopping = mutation.command === 'control_goal_agent_turn' && mutation.action === 'stop';
    if (!snapshot || !(stopping ? canStopTurn(mutation.turnId) : usable())) return;
    const request = { requestId: options.makeId(), expectedRevision: snapshot.revision, mutation };
    if (isLocalSearch(request)) void performSearch(request, undefined, searchControl);
    else void perform(request);
  }
  async function updateSession(request: Request): Promise<AgentResult> {
    try {
      return await adapter.mutate({
        goalId: goal.id, requestId: request.requestId, expectedRevision: request.expectedRevision,
      }, request.mutation);
    } catch { return { ok: false, code: 'unconfirmed' }; }
  }

  let cancelSearchFocus: (() => void) | null = null;
  function followSearch(origin: HTMLElement, request: SavedSearchRequest) {
    const controller = new AbortController();
    const options = { capture: true, signal: controller.signal };
    const query = terms.value;
    const viewport = doc.defaultView!;
    const retrying = origin === retrySearch;
    let left = viewport.scrollX, top = viewport.scrollY;
    const scrolled = () => viewport.scrollX !== left || viewport.scrollY !== top;
    let owner = origin;
    let transferring = false;
    let stayedHere = position.capture();
    const waiting = () => alive && view.pendingSearch?.request === request &&
      doc.activeElement === owner && !controller.signal.aborted && stayedHere() &&
      terms.value === query && doc.getSelection()?.isCollapsed !== false && (!retrying || !scrolled()) &&
      (owner !== terms || terms.selectionStart === terms.selectionEnd);

    // Most local reads settle immediately. A slow read has its own visible
    // destination. Never interrupt later input or navigation, even a return
    // to the original field with the original value.
    const timer = setTimeout(() => {
      if (!alive || view.pendingSearch?.request !== request || savedSearchFeedback?.kind !== 'loading'
        || snapshot?.revision !== request.expectedRevision) return;
      if (!waiting()) {
        setStatus(searchingSavedVacancies, true);
        return;
      }
      transferring = true;
      focusWorkspaceControl(outcome, retrying ? response : searchArea);
      transferring = false;
      owner = outcome;
      stayedHere = position.capture();
      left = viewport.scrollX;
      top = viewport.scrollY;
    }, 1000);
    function cancel() {
      clearTimeout(timer);
      controller.abort();
      if (cancelSearchFocus === cancel) cancelSearchFocus = null;
    }
    cancelSearchFocus = cancel;
    for (const kind of ['input', 'pointerdown', 'compositionstart', 'visibilitychange']) {
      doc.addEventListener(kind, cancel, options);
    }
    doc.addEventListener('keydown', event => { if (!heldRetryEvents.has(event)) cancel(); }, options);
    if (retrying) {
      viewport.addEventListener('scroll', () => { if (!transferring && scrolled()) cancel(); }, options);
      doc.addEventListener('copy', cancel, options);
    }
    doc.addEventListener('focusout', () => { if (!transferring) cancel(); }, options);
    doc.addEventListener('selectionchange', () => {
      if (!transferring && (doc.getSelection()?.isCollapsed === false ||
        (owner === terms && terms.selectionStart !== terms.selectionEnd))) cancel();
    }, options);
    return { waiting, cancel };
  }

  async function performSearch(request: SavedSearchRequest, returning?: SavedSearchAttempt, control?: HTMLElement) {
    if (activePersonalPreparation() || opportunitiesParked()) return;
    const query = request.mutation.action.terms;
    const initiating = doc.activeElement;
    const origin = !returning && initiating instanceof HTMLElement && searchArea.contains(initiating) ? initiating : null;
    // A listing holding typed words stays open over the new results.
    if (listingInspection && !listingInspection.preparation?.holdsWords?.()) closeInspection();
    mutating = true;
    savedSearchFeedback = {
      kind: 'loading', terms: query, retrying: control === retrySearch,
      replaying: !returning && request === view.pendingSearch?.request,
    };
    draw();
    if (origin && (origin === control || origin === retrySearchRequest)) {
      revealWorkspaceControl(origin, origin === retrySearch ? response : searchArea);
    }
    const attempt = returning ?? { request, response: updateSession(request) };
    view.pendingSearch = attempt;
    const follow = control && origin === control ? followSearch(origin, request) : null;
    setStatus(follow?.waiting() ? '' : searchingSavedVacancies, true);
    scheduleRead();
    const result = await attempt.response;
    const stayed = follow?.waiting();
    follow?.cancel();
    if (!alive || view.pendingSearch !== attempt) return;
    mutating = false;
    delete view.pendingSearch;
    // A replay returns today's session, including changes committed after
    // this operation. Only the immediate successor can carry its search terms.
    const accepted = result.ok && result.value.goalId === goal.id && result.value.revision > request.expectedRevision;
    const revision = accepted ? result.value.revision : request.expectedRevision;
    const advanced = accepted && revision !== request.expectedRevision + 1;
    const superseded = snapshot && snapshot.revision > revision ? snapshot : null;
    if (superseded) {
      // A separate check or model turn advanced the session. This also applies
      // to failed receipts, including a second loss after a deliberate retry.
      savedSearchFeedback = null;
      if (!status.textContent || status.textContent === searchingSavedVacancies) {
        setStatus(savedMatchCount(Math.min(20, superseded.vacancies.length)), true);
      }
    } else if (accepted) {
      apply(result.value);
      if (snapshot) settleFences(snapshot);
      savedSearchFeedback = advanced ? { kind: 'advanced', revision } : { kind: 'complete', terms: query, revision };
    } else {
      const code = result.ok ? 'unconfirmed' : result.code;
      const message = code === 'unavailable' ? savedSearchFailure : failure[code];
      const checkFirst = code === 'stale_revision' || code === 'request_conflict';
      if (code === 'unconfirmed') {
        view.pendingSearch = attempt;
        savedSearchFeedback = { kind: 'unconfirmed', terms: query, message, checked: false };
      } else {
        if (checkFirst) current = false;
        savedSearchFeedback = { kind: 'failed', terms: query, message, checkFirst };
      }
    }
    // The one polite fallback serves interrupted reads and recovery actions.
    const focusResult = stayed && !superseded && !advanced;
    draw(focusResult);
    if (!superseded && (!focusResult || doc.activeElement !== outcome)) {
      setStatus(advanced ? laterSessionResults : outcome.textContent || '', true);
    }
    if (listingInspection) {
      setStatus(status.textContent + ' What you typed stays open. Back to saved results shows the results.', true);
    }
    scheduleRead();
  }

  function matchesOrdinaryMailReview(item: AgentApplication, action: MailReviewAction, before: AgentSnapshot) {
    const { review } = item;
    const at = action.recipient.lastIndexOf('@');
    const canonicalRecipient = action.recipient.slice(0, at + 1) + action.recipient.slice(at + 1).toLowerCase();
    if (item.status !== 'review' || review.accountId !== action.accountId || review.accountGeneration !== action.accountGeneration ||
      review.recipient !== canonicalRecipient || review.subject !== trimUnicodeWhitespace(action.subject) ||
      review.body !== trimUnicodeWhitespace(action.body)) return false;
    const campaign = action.campaignPacket ?? action.pantaPacket;
    if (campaign) {
      const recorded = review.campaignMail?.packet;
      if (!recorded || recorded.assessmentId !== campaign.assessmentId ||
        recorded.operation.packetVersionId !== campaign.operation.packetVersionId ||
        recorded.operation.reviewDigest !== campaign.operation.reviewDigest) return false;
      return 'campaignId' in campaign ? 'campaignId' in recorded && recorded.campaignId === campaign.campaignId :
        'contextId' in recorded && recorded.contextId === campaign.contextId;
    }
    const vacancy = before.context.selectedVacancy;
    return !review.campaignMail && !!vacancy && before.packet?.vacancyId === vacancy.id &&
      review.vacancyId === vacancy.id && review.vacancyTitle === vacancy.title &&
      review.packetOperationId === before.packet.operationId && review.packetVersion === before.packet.version;
  }

  async function perform(request: Request) {
    const { mutation } = request;
    if (activePersonalPreparation() &&
      !(mutation.command === 'control_goal_agent_turn' && mutation.action === 'stop' && canStopTurn(mutation.turnId))) return;
    const before = snapshot;
    const submittedMailBinding = mutation.command === 'update_goal_agent_session' && mutation.action.kind === 'review_application' && before
      ? currentMailBinding(before) : null;
    const initiating = doc.activeElement instanceof HTMLElement ? doc.activeElement.dataset.agentFocus : undefined;
    const model = mutation.command === 'run_goal_agent_turn' ||
      (mutation.command === 'control_goal_agent_turn' && mutation.action === 'resume');
    const sending = mutation.command === 'send_goal_agent_application' ? mutation.applicationId : null;
    if (sending) {
      if (sendStorageUnavailable || fenced(sending)) return;
      if (!writeFence(sending, request.requestId)) {
        setStatus('Kareero could not record the send attempt on this device. The application was not submitted.');
        draw();
        return;
      }
    }
    if (sending) submittingApplication = sending;
    askedAboutEmployer = null;
    if (model) startingTurn = true;
    else mutating = true;
    retryLocal = null;
    draw();
    setStatus(model ? 'Waiting for the selected model…' : sending ? 'Waiting for the original send attempt…' : 'Working on this session…');
    scheduleRead();
    const result = await updateSession(request);
    if (!alive) return;
    if (sending) submittingApplication = null;
    if (model) startingTurn = false;
    else mutating = false;
    if (result.ok && result.value.goalId === goal.id && result.value.revision >= request.expectedRevision) {
      apply(result.value);
      if (snapshot) settleFences(snapshot);
      if (model) uncertainTurn = null;
      setStatus(sending ? 'Application outcome checked.' : 'Session updated.');
      if (mutation.command === 'update_goal_agent_session' && mutation.action.kind === 'review_application') {
        const action = mutation.action;
        if (!before || !result.value.applications.some(item => matchesOrdinaryMailReview(item, action, before))) {
          setStatus('Could not confirm the application review for these materials. Your draft remains here.');
        } else if (mailDraft.binding === submittedMailBinding && mailDraft.accountGeneration === action.accountGeneration &&
          mailDraft.recipient.trim() === action.recipient && mailDraft.subject === action.subject && mailDraft.body === action.body) {
          clearMail();
          if (snapshot && currentMailBinding(snapshot) !== submittedMailBinding) applications = undefined;
          else for (const id of ['agent-account', 'agent-recipient', 'agent-subject', 'agent-message']) {
            const field = doc.getElementById(id) as HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement | null;
            if (field) field.value = '';
          }
        } else if (dirtyMail()) setStatus('The earlier application review is recorded. Your current draft remains here.');
      }
    } else {
      const code = result.ok ? 'unconfirmed' : result.code;
      if (code === 'unconfirmed' || code === 'stale_revision' || code === 'request_conflict') current = false;
      if (code === 'unconfirmed' && mutation.command === 'update_goal_agent_session') retryLocal = request;
      if (code === 'unconfirmed' && mutation.command === 'run_goal_agent_turn' &&
        !snapshot?.turns.some(turn => turn.id === request.requestId)) {
        uncertainTurn = { id: request.requestId, expectedRevision: request.expectedRevision, resumed: false };
      }
      if (code === 'unconfirmed' && mutation.command === 'control_goal_agent_turn' && mutation.action === 'resume') {
        uncertainTurn = { id: mutation.turnId, expectedRevision: request.expectedRevision, resumed: true };
      }
      const approving = mutation.command === 'update_goal_agent_session' && mutation.action.kind === 'approve_application'
        ? mutation.action.applicationId : null;
      const asked = sending ?? approving;
      if (asked && asksAboutEmployer(code)) askedAboutEmployer = asked;
      // A refusal is made before the send is claimed, so it can be tried again.
      // While another send of this application runs, the mark stays.
      if (sending && isDeliveryRefusal(code) && code !== 'operation_in_progress') {
        writeFence(sending, null);
      }
      const unsent = code === 'unconfirmed' && !sending && isDelivery(mutation);
      setStatus(result.ok ? failure.unconfirmed : unsent ? unconfirmedSave : refusalText(result, isDelivery(mutation)));
      // A refusal for the vacancy shows its saved state beside the application.
      if (code.startsWith('vacancy_')) refreshVacancyChecks();
    }
    const active = doc.activeElement;
    const stillOwnsFocus = initiating && active instanceof HTMLElement && active.dataset.agentFocus === initiating;
    draw();
    if (sending && stillOwnsFocus && doc.activeElement === check) {
      focusKey('application-' + sending);
    }
    if (result.ok && stillOwnsFocus && mutation.command === 'update_goal_agent_session' &&
      mutation.action.kind === 'record_vacancy_search' && mutation.action.vacancyId === selected()?.id &&
      (doc.activeElement === savedHeading || doc.activeElement === check)) {
      const assessment = selectedWork.querySelector<HTMLButtonElement>('[data-agent-focus="check-assessment"]');
      if (assessment) focusWorkspaceControl(assessment, assessment.closest('header'));
    }
    if (result.ok && stillOwnsFocus && doc.activeElement === check && mutation.command === 'update_goal_agent_session') {
      const action = mutation.action;
      if (action.kind === 'approve_application') focusKey('send-' + action.applicationId);
      else if (action.kind === 'revoke_application') focusKey('application-' + action.applicationId);
    }
    scheduleRead();
  }

  function openModelReview() {
    const choice = modelSelection();
    const command = instruction.value.trim();
    if (!snapshot || !choice || !usable() || startingTurn || uncertainTurn !== null || hasRunningTurn()) return;
    if (!command) { setStatus('Enter an instruction before asking the agent.'); instruction.focus(); return; }
    const savedVacancySearch = searchFirst.input.checked ? { terms: trimUnicodeWhitespace(searchTerms.value) } : null;
    if (savedVacancySearch && !validSearchTerms(savedVacancySearch.terms)) {
      setStatus(searchProblem);
      searchTerms.focus();
      return;
    }
    const scope = {
      includeSessionNote: !savedVacancySearch && !includeNote.input.disabled && includeNote.input.checked,
      includeSelectedVacancy: !savedVacancySearch && !includeVacancy.input.disabled && includeVacancy.input.checked,
    };
    review = { model: choice, revision: snapshot.revision, instruction: command, scope,
      note: scope.includeSessionNote ? snapshot.context.note : null,
      vacancy: scope.includeSelectedVacancy ? selected() : null, savedVacancySearch };
    drawModelReview(true);
  }
  function drawModelReview(focus = false) {
    modelReview.replaceChildren();
    const request = review;
    if (!request) return;
    const box = el('section', undefined, 'feedback agent-review');
    const heading = el('h3', 'Review model request');
    heading.tabIndex = -1;
    const fields: [string, string][] = [
      ['Model', request.model.label], ['Destination', request.model.destination], ['Instruction', request.instruction],
    ];
    if (request.savedVacancySearch) {
      fields.push(['Action', 'Search saved vacancies for this goal'], ['Search terms', request.savedVacancySearch.terms || recentSavedVacancies]);
    } else {
      fields.push(['Goal title', goal.title]);
      if (goal.aim !== null) fields.push(['Goal aim', goal.aim]);
      if (request.note !== null) fields.push(['Saved session note', request.note]);
      if (request.vacancy) {
        fields.push(['Saved vacancy', request.vacancy.title], ['Vacancy employer', request.vacancy.employer ?? 'Unknown'],
          ['Vacancy source', request.vacancy.provider], ['Observed', request.vacancy.observedAt]);
      }
    }
    const disclosure = request.savedVacancySearch
      ? 'The model receives your instruction and the bounded local search result. Use the saved assessment to compare a vacancy with your confirmed evidence.'
      : 'During this turn, the model can receive results from its allowed local tools: saved vacancy summaries, listing assessment findings and the number of confirmed facts available for a packet.';
    box.append(heading, el('p', request.model.local
      ? 'This request goes to the local model on this device.'
      : 'This request shares the information below with the selected provider.'),
      facts(fields), el('p', disclosure, 'supporting'), actions(
        button('Ask the agent', 'ask-model', () => {
          if (review !== request || !usable() || startingTurn || uncertainTurn || snapshot?.revision !== request.revision ||
            modelSelection()?.generation !== request.model.generation) return;
          review = null;
          ask.focus();
          drawModelReview();
          start({
            command: 'run_goal_agent_turn', modelId: request.model.id, connectionGeneration: request.model.generation,
            instruction: request.instruction, contextScope: request.scope,
            ...(request.savedVacancySearch ? { savedVacancySearch: request.savedVacancySearch } : {}),
          });
        }, true),
        button('Cancel model request', 'cancel-model', () => {
          review = null;
          ask.focus();
          drawModelReview();
        }),
      ));
    modelReview.append(box);
    if (focus) heading.focus();
  }

  let conversationContent = '';
  function drawHistory() {
    // A new list of matches can arrive while a reply is selected. Keep its
    // text nodes, but re-evaluate which turn controls can still be used.
    const content = JSON.stringify(snapshot?.turns ?? []);
    if (content === conversationContent) {
      for (const control of history.querySelectorAll<HTMLButtonElement>('[data-agent-focus^="stop-"]')) {
        const turnId = control.dataset.agentFocus!.slice('stop-'.length);
        block(control, !canStopTurn(turnId));
      }
      for (const control of history.querySelectorAll<HTMLButtonElement>('[data-agent-focus^="resume-"]')) {
        block(control, !canResumeTurn());
      }
      return;
    }
    conversationContent = content;
    preserveFocus(history, () => {
      history.replaceChildren();
      if (!snapshot?.turns.length) return;
      history.append(el('h3', 'Conversation'));
      for (const turn of snapshot.turns) {
        const item = el('article', undefined, 'agent-record');
        item.append(el('p', turnState[turn.status], 'agent-state'));
        if (turn.savedVacancySearch) {
          item.append(facts([['Action', 'Saved vacancy search'], ['Search terms', turn.savedVacancySearch.terms || recentSavedVacancies]]));
        }
        for (const entry of turn.entries) {
          const label = entry.kind === 'instruction' ? 'You'
            : entry.kind === 'reply' ? 'Model reply'
              : entry.kind === 'tool_result' ? 'Local tool result' : 'Agent action';
          item.append(el('p', label + ' · ' + entry.createdAt, 'hint'), el('p', entry.text, 'agent-verbatim'));
          const outcome = agentToolOutcome(entry);
          if (outcome) item.append(el('p', outcome, 'supporting'));
        }
        if (turn.status === 'model_output_invalid') {
          item.append(el('p', 'You can edit the instruction or choose a model, then review a new request.', 'supporting'),
            actions(button('Edit this instruction', 'edit-instruction-' + turn.id, () => {
              instruction.value = turn.instruction;
              instructionEdited = true;
              view.instruction = instruction.value;
              invalidateReview();
              instruction.focus();
            })));
        } else if (turn.status === 'running') {
          item.append(actions(button('Stop turn', 'stop-' + turn.id,
            () => start({ command: 'control_goal_agent_turn', turnId: turn.id, action: 'stop' }), false, !canStopTurn(turn.id))));
        } else if (['stopped', 'interrupted', 'disconnected'].includes(turn.status)) {
          item.append(actions(button('Resume this turn', 'resume-' + turn.id,
            () => start({ command: 'control_goal_agent_turn', turnId: turn.id, action: 'resume' }),
            false, !canResumeTurn())));
        }
        history.append(item);
      }
    }, check);
  }

  function opportunitiesParked() {
    return listingInspection?.preparation?.kind === 'manual-packet';
  }

  function retirePreparation(inspection: ListingInspection) {
    const preparation = inspection.preparation;
    if (!preparation) return;
    delete inspection.preparation;
    preparation.dispose();
    preparation.editor.remove();
    if (alive && preparation.kind === 'manual-packet') saved.hidden = !snapshot && !openSavedSearch;
  }

  function closeInspection() {
    const inspection = listingInspection;
    listingInspection = null;
    if (inspection) {
      inspection.applicationHistory?.dispose();
      inspection.cancelPreparationRead?.();
      retirePreparation(inspection);
    }
    savedItems.hidden = false;
    response.hidden = false;
    detail.hidden = true;
    detail.replaceChildren();
    updateSavedJump();
  }

  function approveReferenceDeparture(signal: AbortSignal, opener: HTMLElement | null): ReturnType<Parameters<RegisterGoalPacket>[0]> {
    const revision = referenceRevision;
    const current = () => alive && personalReferences.isConnected && !signal.aborted &&
      !doc.hidden && revision === referenceRevision;
    if (!current()) return false;
    if (!personalReferences.childElementCount) return { current };
    return new Promise<PacketDepartureApproval | false>(resolve => {
      const choice = el('div', undefined, 'packet-confirm');
      const message = el('p', 'Leaving this Agent session will discard your unverified wording.');
      message.id = 'agent-personal-leave-' + ++nextPersonalReference;
      const finish = (answer: PacketDepartureApproval | false) => {
        signal.removeEventListener('abort', cancel);
        choice.remove();
        resolve(answer);
      };
      const cancel = () => finish(false);
      const keep = button('Stay with my wording', 'keep-personal-wording', () => {
        if (!current()) { cancel(); return; }
        const restore = choice.contains(doc.activeElement);
        cancel();
        if (restore && opener?.isConnected && !opener.closest('[hidden], [inert], [aria-hidden=true]'))
          focusWithoutMovingReadingPosition(opener);
      });
      const leave = button('Leave and discard unverified wording', 'leave-personal-wording', () => {
        finish(current() ? { current } : false);
      });
      for (const control of [keep, leave]) {
        control.dataset.packetDeparture = '';
        control.dataset.personalWordingDecision = '';
        control.setAttribute('aria-describedby', message.id);
      }
      choice.append(message, actions(keep, leave));
      signal.addEventListener('abort', cancel, { once: true });
      // Keep the text reference separate from the departure controls.
      personalReferences.after(choice);
      focusWithoutMovingReadingPosition(keep);
      if (current() && doc.activeElement === keep) revealWorkspaceControl(keep, choice);
      else cancel();
    });
  }

  function preservePersonalWording(item: AgentVacancy, words: PersonalPacketWord[]) {
    if (!words.length) return;
    const reference = el('section', undefined, 'agent-personal-reference');
    const heading = el('h3', 'Unverified wording from a closed application');
    const key = ++nextPersonalReference;
    heading.id = 'agent-personal-reference-' + key;
    heading.tabIndex = -1;
    reference.setAttribute('aria-labelledby', heading.id);
    const context = el('p', goal.title + ' · ' + item.title + ' · Listing ID ' + manualListingId(item.id));
    const explanation = el('p', 'This wording is only a reference. It cannot be submitted or recovered after leaving this Agent session.');
    const fields = el('dl');
    for (const { label, text } of words) fields.append(el('dt', label), el('dd', text));
    const remove = button('Remove this wording reference', 'remove-personal-reference-' + key, () => {
      if (reference.parentElement !== personalReferences) return;
      const restore = reference.contains(doc.activeElement);
      const other = reference.nextElementSibling ?? reference.previousElementSibling;
      reference.remove();
      referenceRevision++;
      referenceRegistration?.changed();
      if (restore) focusWorkspaceControl(other?.querySelector<HTMLElement>('h3') ?? check);
    });
    remove.dataset.personalWordingDecision = '';
    remove.setAttribute('aria-describedby', heading.id);
    reference.append(heading, context, explanation, fields, remove);
    personalReferences.append(reference);
    referenceRevision++;
    if (referenceRegistration) referenceRegistration.changed();
    else referenceRegistration = options.registerPacket?.(approveReferenceDeparture);
  }

  function invalidateInspection(workspace: HTMLElement) {
    const ownedFocus = workspace.contains(doc.activeElement);
    const inspection = listingInspection;
    const packet = inspection?.preparation;
    const words = packet?.kind === 'manual-packet' ? packet.takePersonalWording?.() : undefined;
    closeInspection();
    if (inspection && words?.length) preservePersonalWording(inspection.item, words);
    if (ownedFocus) focusWorkspaceControl(savedHeading, response);
  }

  function backToResults(inspection: ListingInspection) {
    if (listingInspection !== inspection || opportunitiesParked()) return;
    closeInspection();
    const { control, top, item } = inspection;
    const original = control.isConnected ? control :
      Array.from(savedItems.querySelectorAll<HTMLButtonElement>('[data-agent-focus]'))
        .find(button => button.dataset.agentFocus === control.dataset.agentFocus);
    const currentRow = shownVacancies().find(row => row.id === item.id);
    if (inspection.sourceUnavailable || !original || !currentRow || !sameSummary(item, currentRow)) {
      if (inspection.sourceUnavailable) setStatus('The linked listing could not be confirmed. Review the current saved results.');
      focusWorkspaceControl(savedHeading, response);
      return;
    }
    restorePreparationControl(original, top);
  }

  function shownVacancies() {
    const chosen = selected();
    const rows = snapshot?.vacancies.slice(0, 20) ?? [];
    return chosen && !rows.some(row => row.id === chosen.id) ? [...rows, chosen] : rows;
  }

  function presentEvidence(inspection: ListingInspection, evidence?: HTMLElement, unavailable = false) {
    if (!alive || listingInspection !== inspection) return;
    const same = shownVacancies().filter(row => row.id === inspection.item.id);
    if (same.length !== 1 || !sameSummary(inspection.item, same[0])) evidence = undefined;
    const message = evidence ? 'Saved listing loaded.' : unavailable ? 'Could not read the saved listing.'
      : 'Listing unavailable in this goal.';
    inspection.message.textContent = message;
    if (evidence) inspection.body.append(evidence);
    setStatus(message, true);
  }

  async function readBrowserObservation(item: AgentVacancy): Promise<BrowserListing | undefined> {
    const listings = await options.readBrowserListings(goal.id);
    if (!consistentBrowserListings(listings)) throw new Error('Unconfirmed Browser listing');
    const found = listings.find(row => browserAssessmentId(row) === item.id);
    if (!found) return undefined;
    if (item.title !== found.payload.title || item.employer !== found.payload.employer ||
      item.observedAt !== found.payload.observedAt) throw new Error('Changed Browser listing');
    return found;
  }

  async function inspectListing(item: AgentVacancy, control: HTMLButtonElement) {
    if (!alive || !savedItems.contains(control) || listingInspection) return;
    clearEarlierSelection();
    const listingId = manualListingId(item.id);
    const heading = el('h3', item.title);
    heading.tabIndex = -1;
    heading.dataset.agentFocus = listingId ? 'manual-listing-detail' : 'browser-listing-detail';
    const message = el('p', 'Reading the saved listing…', 'supporting');
    const body = el('div');
    const header = el('div', undefined, 'agent-detail-heading');
    header.dataset.focusContext = '';
    const caption = (row: AgentVacancy) => [vacancySource(row), row.employer, savedTime(row.observedAt)].filter(Boolean).join(' · ');
    const summary = el('p', caption(item), 'saved-caption');
    const back = button('Back to saved results', 'back-saved-results', () => {
      const leave = () => backToResults(inspection);
      // An assessment open under this listing may hold typed excerpts.
      const preparation = inspection.preparation;
      if (preparation?.requestLeave) preparation.requestLeave(back, leave, 'the saved results');
      else leave();
    });
    back.classList.add('agent-detail-back');
    const controls = actions(back);
    controls.classList.add('agent-detail-actions');
    const inspection: ListingInspection = { item, control, top: control.getBoundingClientRect().top,
      message, body, header, actions: controls, back };
    listingInspection = inspection;
    header.append(heading, summary);
    const peers = shownVacancies().filter(row => row.id !== item.id && row.title === item.title && caption(row) === caption(item));
    if (peers.length) {
      const sourceReference = (row: AgentVacancy) => manualListingId(row.id) ?? browserReference(row) ?? row.id;
      const reference = sourceReference(item);
      header.append(el('p', 'Reference ' + (peers.some(row => sourceReference(row) === reference) ? item.id : reference), 'saved-caption'));
    }
    header.append(message, controls);
    detail.replaceChildren(header, body);
    savedItems.hidden = response.hidden = true;
    updateSavedJump();
    detail.hidden = false;
    focusWorkspaceControl(heading, header);
    setStatus('Reading the saved listing…', true);
    try {
      if (listingId && item.provider === 'Manual') {
        const result = await adapter.readManualListing(goal.id, listingId);
        if (!alive || listingInspection !== inspection) return;
        if (!result) { presentEvidence(inspection); return; }
        if (!isManualListing(result) || result.goalId !== goal.id || result.listingId !== listingId || result.title !== item.title
          || result.enteredAt !== item.observedAt || result.employer !== item.employer) {
          presentEvidence(inspection, undefined, true);
          return;
        }
        const evidence = manualListingEvidence(doc, result, result.enteredAt, goal.title);
        presentEvidence(inspection, evidence);
        if (inspection.body.contains(evidence)) manualPreparation(inspection, result);
        return;
      }
      if (item.provider !== 'Browser' || !item.id.startsWith('browser:')) {
        presentEvidence(inspection, undefined, true);
        return;
      }
      const found = await readBrowserObservation(item);
      if (!alive || listingInspection !== inspection) return;
      if (!found) { presentEvidence(inspection); return; }
      const original = found.payload;
      const article = browserListingEvidence(doc, found);
      article.querySelector('h3')!.textContent = 'Listing details';
      const facts = article.querySelector('dl')!;
      facts.prepend(el('dt', 'Goal'), el('dd', goal.title));
      if (original.schemaVersion === 1) facts.append(el('dt', 'Listing ID'), el('dd', original.source.listingId));
      presentEvidence(inspection, article);
      if (inspection.body.contains(article)) browserPreparation(inspection, found);
    } catch {
      presentEvidence(inspection, undefined, true);
    }
  }

  function observeListingReading(ignoreHeldModifier = false) {
    const owner = doc.activeElement;
    const stayed = position.capture();
    const viewport = doc.defaultView!;
    const scroller = doc.scrollingElement;
    const top = viewport.scrollY, left = viewport.scrollX;
    const scrollTop = scroller?.scrollTop, scrollLeft = scroller?.scrollLeft;
    const selectedText = () => {
      const range = doc.getSelection();
      return range && !range.isCollapsed
        ? [range.anchorNode, range.anchorOffset, range.focusNode, range.focusOffset] : null;
    };
    const initialSelection = selectedText();
    const controller = new AbortController();
    let interrupted = false;
    const interrupt = () => { interrupted = true; };
    const options = { capture: true, signal: controller.signal };
    for (const event of ['focusin', 'input', 'pointerdown', 'copy', 'visibilitychange'])
      doc.addEventListener(event, interrupt, options);
    doc.addEventListener('keydown', event => {
      if (!heldRetryEvents.has(event) && !(ignoreHeldModifier && heldSearchKeys.size && isListingEnterModifier(event))) interrupt();
    }, options);
    doc.addEventListener('selectionchange', () => {
      const now = selectedText();
      if (now === null && initialSelection === null) return;
      if (now === null || initialSelection === null || now.some((part, index) => part !== initialSelection[index])) interrupt();
    }, options);
    const scrollChanged = (event: Event) => {
      const rootScroll = event.target === event.currentTarget || event.target === viewport ||
        event.target === doc || event.target === scroller;
      if (!rootScroll || viewport.scrollY !== top || viewport.scrollX !== left ||
          scroller?.scrollTop !== scrollTop || scroller?.scrollLeft !== scrollLeft) interrupt();
    };
    // A completed reveal can report its scroll in a later browser turn. A new
    // position, even one subsequently reversed, belongs to the reader.
    viewport.addEventListener('scroll', scrollChanged, options);
    doc.addEventListener('scroll', scrollChanged, options);
    return {
      current: () => !interrupted && doc.activeElement === owner && stayed(),
      cancelled: () => controller.signal.aborted,
      stop: () => controller.abort(),
    };
  }

  function listingApplicationHistory(inspection: ListingInspection, listing: BrowserListing, container: HTMLElement,
    retireSource: () => void) {
    const choices = el('div', undefined, 'actions agent-listing-applications');
    choices.setAttribute('role', 'group');
    choices.setAttribute('aria-label', 'Accepted applications for this listing');
    const open = button('Application history for this listing', 'listing-application-history', () => void enter(open));
    let expanded = false;
    let signature = '';
    let sequence = 0;
    let pendingReading: ReturnType<typeof observeListingReading> | null = null;
    let active: { receipt: Acceptance; origin: HTMLButtonElement; top: number } | null = null;
    let returnControl: HTMLButtonElement | null = null;
    let destination: ReturnType<typeof showAcceptedApplication> | null = null;

    const owns = () => alive && listingInspection === inspection && container.isConnected && !container.hidden && !inspection.preparation;
    const sourceCurrent = () => {
      const rows = shownVacancies().filter(row => row.id === inspection.item.id);
      return rows.length === 1 && sameSummary(rows[0], inspection.item);
    };
    async function checkSource() {
      try {
        const observed = await readBrowserObservation(inspection.item);
        return owns() && sourceCurrent() && !!observed && exactCapture(listing, observed);
      } catch { return false; }
    }
    function candidates() {
      if (!current || !snapshot || !sourceCurrent() || inspection.sourceUnavailable) return [];
      return snapshot.applications.filter(item => item.review.vacancyId === inspection.item.id &&
        item.review.vacancyTitle === inspection.item.title && !item.review.campaignMail && receiptFor(item))
        .sort((a, b) => {
          const time = (item: AgentApplication) => item.receipt!.settledAt;
          const fraction = (value: string) => (value.match(/\.(\d+)/)?.[1] ?? '').padEnd(9, '0');
          return Date.parse(time(b)) - Date.parse(time(a)) ||
            fraction(time(b)).localeCompare(fraction(time(a))) || a.id.localeCompare(b.id);
        });
    }
    function match(receipt: Acceptance) {
      return candidates().find(item => {
        const accepted = receiptFor(item);
        return accepted && sameReceipt(receipt, accepted);
      });
    }
    function heading(item: AgentApplication) {
      const nodes = [...applicationList.querySelectorAll<HTMLElement>('[data-agent-focus]')]
        .filter(node => node.dataset.agentFocus === 'application-' + item.id);
      return nodes.length === 1 ? nodes[0] : null;
    }
    function note(message: string) {
      inspection.message.textContent = message;
      setStatus(message, true);
    }
    function cancelRead() {
      sequence++;
      pendingReading?.stop();
      pendingReading = null;
    }
    function end() {
      cancelRead();
      active = null;
      destination?.dispose();
      destination = null;
      returnControl?.remove();
      returnControl = null;
    }
    function restoreOrigin(visit: NonNullable<typeof active>) {
      const original = match(visit.receipt) ? (visit.origin.isConnected ? visit.origin :
        [...choices.querySelectorAll<HTMLButtonElement>('[data-agent-focus]')]
          .find(node => node.dataset.agentFocus === visit.origin.dataset.agentFocus)) : null;
      const fallback = open.isConnected && !open.hidden ? open : inspection.back;
      const target = original && !original.closest('[hidden]') ? original : fallback;
      restorePreparationControl(target, visit.top);
    }
    function render() {
      const items = owns() && !inspection.actions.hidden ? candidates() : [];
      open.hidden = !items.length;
      if (items.length && !open.isConnected) {
        inspection.actions.insertBefore(open, inspection.back);
        inspection.actions.after(choices);
      } else if (!items.length) { open.remove(); choices.remove(); }
      if (items.length > 1 || expanded) open.setAttribute('aria-expanded', String(expanded));
      else open.removeAttribute('aria-expanded');
      open.setAttribute('aria-label', 'Application history for this listing' + (items.length ? ' · ' + items.length + ' accepted' : ''));
      choices.hidden = !expanded || !items.length;
      const displayed = expanded ? items : [];
      const key = JSON.stringify(displayed.map(item => [receiptFor(item), item.review.accountLabel, item.review.recipient,
        item.review.subject, item.review.packetVersion]));
      if (key !== signature) {
        signature = key;
        preserveFocus(choices, () => {
          choices.replaceChildren(...displayed.map(item => {
            const receipt = receiptFor(item)!;
            const choice = button('', 'listing-application-' + item.id, () => void enter(choice, receipt));
            describeApplicationChoice(choice, acceptedCaption(item, receipt, displayed));
            return choice;
          }));
        }, open);
      }
      if (!active) return;
      const accepted = match(active.receipt);
      const target = accepted && heading(accepted);
      if (!owns()) { end(); return; }
      if (!target && inspection.message.textContent !== 'The earlier application could not be confirmed. Return to the saved listing.') {
        note('The earlier application could not be confirmed. Return to the saved listing.');
      }
      const visit = active;
      const replies = accepted ? replyHistory.mountedPanel(accepted) : null;
      if (destination && destination.heading === target && destination.replies === replies && returnControl?.isConnected) return;
      destination?.dispose();
      destination = null;
      if (!target && returnControl?.isConnected && returnControl.nextElementSibling === applicationList) return;
      returnControl?.remove();
      const exit = button(expanded ? 'Back to listing history' : 'Back to listing', 'return-listing-application', () => {
        if (visit === active && returnControl === exit) void back();
      });
      returnControl = exit;
      if (!target || !accepted) {
        applicationList.before(exit);
        return;
      }
      destination = showAcceptedApplication({
        heading: target, caption: acceptedCaption(accepted, visit.receipt, items), receipt: visit.receipt, replies, back: exit, button,
        current() {
          if (!owns() || active !== visit || pendingReading || inspection.cancelPreparationRead ||
              reading || mutating || returnControl !== exit) return false;
          const item = match(visit.receipt);
          return !!item && target === heading(item) && replyHistory.mountedPanel(item) === replies;
        },
      });
    }

    async function enter(origin: HTMLButtonElement, requested?: Acceptance) {
      if (!owns() || open.hidden || active || pendingReading || inspection.cancelPreparationRead || !acceptsInput(origin) ||
          (requested ? !choices.contains(origin) || origin.dataset.agentFocus !== 'listing-application-' + requested.applicationId || !match(requested)
            : origin !== open)) return;
      const originalChoices = candidates().map(item => receiptFor(item)!);
      const attempt = ++sequence;
      const top = origin.getBoundingClientRect().top;
      const waiting = observeListingReading();
      pendingReading = waiting;
      const ownsRead = () => owns() && attempt === sequence && waiting.current();
      let sourceConfirmed = false;
      let sessionConfirmed = false;
      try {
        sourceConfirmed = await checkSource();
        if (sourceConfirmed && ownsRead()) {
          sessionConfirmed = await refresh(false, false);
          if (sessionConfirmed && ownsRead()) sourceConfirmed = await checkSource();
        }
      } finally {
        waiting.stop();
        if (pendingReading === waiting) pendingReading = null;
      }
      if (!ownsRead()) return;
      if (!sourceConfirmed) {
        inspection.sourceUnavailable = true;
        retireSource();
        note('Could not confirm the linked listing for its accepted applications.');
        render();
        focusWorkspaceControl(inspection.back);
        return;
      }
      if (!sessionConfirmed) { note('Could not confirm the accepted applications in the saved session.'); return; }
      const items = candidates();
      if (!requested && (items.length !== originalChoices.length || originalChoices.some(receipt => !match(receipt)))) {
        note('The earlier applications changed. Choose the current history again.');
        return;
      }
      if (!requested && items.length > 1) {
        expanded = !expanded;
        render();
        if (expanded) focusWorkspaceControl(choices.querySelector<HTMLElement>('button')!);
        return;
      }
      const item = requested ? match(requested) : items.length === 1 ? items[0] : undefined;
      const target = item && heading(item);
      const acceptance = item && receiptFor(item);
      if (!target || !acceptance) { note('The earlier application could not be confirmed.'); return; }
      active = { receipt: acceptance, origin, top };
      render();
      destination?.focusCard();
    }

    async function back() {
      const visit = active;
      if (!visit || !owns() || pendingReading || inspection.cancelPreparationRead) return;
      const attempt = ++sequence;
      const waiting = observeListingReading();
      pendingReading = waiting;
      const ownsReturn = () => owns() && active === visit && sequence === attempt;
      const stillWaiting = () => ownsReturn() && waiting.current();
      let sourceConfirmed = false;
      let sessionConfirmed = false;
      try {
        sourceConfirmed = await checkSource();
        if (sourceConfirmed && stillWaiting() && !reading) {
          sessionConfirmed = await refresh(false, false);
          if (sessionConfirmed && stillWaiting()) sourceConfirmed = await checkSource();
        }
      } finally {
        waiting.stop();
        if (pendingReading === waiting) pendingReading = null;
      }
      // A person who has taken up another task retains both their work and
      // the same available Return action for a fresh deliberate activation.
      if (!stillWaiting()) return;
      if (sourceConfirmed && !sessionConfirmed) {
        note('The saved session is being checked or could not be confirmed. Check again before returning.');
        return;
      }
      end();
      if (!sourceConfirmed) {
        inspection.sourceUnavailable = true;
        note('Could not confirm the linked listing in the current saved results.');
        backToResults(inspection);
        return;
      }
      if (!match(visit.receipt)) note('The earlier application could not be confirmed. Return to the saved listing.');
      restoreOrigin(visit);
    }

    inspection.applicationHistory = {
      render,
      cancelRead,
      end,
      dispose() { end(); open.remove(); choices.remove(); },
    };
    render();
  }

  function preparationActions(inspection: ListingInspection, packet: HTMLButtonElement, assess: HTMLButtonElement) {
    inspection.actions.prepend(packet, assess);
    function show(preparation: boolean, back = true) {
      packet.hidden = assess.hidden = !preparation;
      inspection.back.hidden = !back;
      inspection.actions.hidden = !preparation && !back;
    }
    return { show, retire() { show(false); packet.remove(); assess.remove(); } };
  }

  function restorePreparationControl(control: HTMLElement, top: number) {
    const viewport = doc.defaultView!;
    const shift = control.getBoundingClientRect().top - top;
    if (Math.abs(shift) > 1) viewport.scrollTo({ top: viewport.scrollY + shift, behavior: 'instant' });
    focusWithoutMovingReadingPosition(control);
    revealWorkspaceControl(control);
  }

  function browserPreparation(inspection: ListingInspection, listing: BrowserListing) {
    inspection.browserPersonal = true;
    const body = inspection.body;
    const retained = structuredClone(listing);
    const contents = el('div');
    contents.append(...Array.from(body.childNodes));
    const detailBack = inspection.back;
    const ownsInspection = () => alive && listingInspection === inspection && body.isConnected;
    const sameResult = () => {
      const matches = shownVacancies().filter(row => row.id === inspection.item.id);
      return matches.length === 1 && sameSummary(matches[0], inspection.item);
    };
    let checking = false;
    let invitation = 0;

    function update(message: string) {
      inspection.message.textContent = message;
      setStatus(message, true);
    }

    function waitingHere() {
      const waiting = observeListingReading(true);
      const cancel = waiting.stop;
      inspection.cancelPreparationRead = cancel;
      return () => {
        const valid = !waiting.cancelled() && waiting.current();
        cancel();
        if (inspection.cancelPreparationRead === cancel) delete inspection.cancelPreparationRead;
        return valid;
      };
    }

    async function currentCapture() {
      try {
        const found = await readBrowserObservation(inspection.item);
        if (!found) return 'missing';
        return exactCapture(retained, found) ? 'current' : 'changed';
      } catch { return 'changed'; }
    }

    function refuse(outcome: 'missing' | 'changed', waiting: boolean) {
      inspection.sourceUnavailable = true;
      contents.remove();
      preparation.retire();
      inspection.applicationHistory?.render();
      presentEvidence(inspection, undefined, outcome === 'changed');
      if (waiting) focusWorkspaceControl(detailBack);
    }

    function lostResult(waiting: boolean) {
      setStatus('The saved listing is unavailable in the current results.');
      if (waiting || detail.contains(doc.activeElement)) backToResults(inspection);
      else closeInspection();
    }

    async function prepare(kind: 'assessment' | 'packet', origin: HTMLButtonElement) {
      if (!ownsInspection() || checking || inspection.preparation || !usable() ||
          !inspection.actions.contains(origin) || origin.hidden || contents.hidden) return;
      if (!sameResult()) { lostResult(true); return; }
      inspection.applicationHistory?.cancelRead();
      checking = true;
      block(assess, true); block(packet, true);
      const top = origin.getBoundingClientRect().top;
      update('Checking the saved listing…');
      const waiting = waitingHere();
      const outcome = await currentCapture();
      const stayed = waiting();
      checking = false;
      if (!ownsInspection()) return;
      if (!sameResult()) { lostResult(stayed); return; }
      if (outcome !== 'current') { refuse(outcome, stayed); return; }
      block(assess, false); block(packet, false);
      if (!usable()) { update('Check the current saved session before opening the listing.'); return; }
      update('Saved listing loaded.');
      if (!stayed) return;

      inspection.applicationHistory?.end();
      const editor = el('section', undefined, 'vacancy-search');
      let mounted: { dispose(): void } | undefined;
      const visit: ListingPreparation = { kind: 'embedded', editor, dispose: () => mounted?.dispose() };
      inspection.preparation = visit;
      const ownsPreparation = () => ownsInspection() && inspection.preparation === visit;
      contents.hidden = true;
      preparation.show(false, false);
      inspection.applicationHistory?.render();
      body.append(editor);
      const scope = { goalId: goal.id, vacancyId: browserAssessmentId(retained) };
      const leavePreparation = async (ownFocus: boolean, recheckFiles = false) => {
        if (!ownsPreparation() || checking || localCapturedReturn) return;
        checking = true;
        invitation++;
        inspection.cancelPreparationRead?.();
        // A failed check must also retire the old comparison. Only the
        // original listing can be restored after its own successful read.
        retirePreparation(inspection);
        preparation.show(false);
        // A rapid Back to results may cancel the pending source check. Until
        // it succeeds, the cached summary cannot establish the return target.
        inspection.sourceUnavailable = true;
        draw();
        update('Checking the saved listing…');
        if (ownFocus) {
          // Own this reveal before taking the reading snapshot. The outer
          // workspace's queued focus reveal must not move this same Back twice.
          focusWithoutMovingReadingPosition(detailBack);
          revealWorkspaceControl(detailBack, inspection.header);
        }
        const waiting = waitingHere();
        const outcome = await currentCapture();
        const stayed = waiting() && ownFocus;
        checking = false;
        if (!ownsInspection()) return;
        if (!sameResult()) { lostResult(stayed); return; }
        if (outcome !== 'current') { refuse(outcome, stayed); return; }
        inspection.sourceUnavailable = false;
        contents.hidden = false;
        preparation.show(true);
        inspection.applicationHistory?.render();
        update(recheckFiles ? 'The reviewed attachments could not be confirmed. Reopen the saved version to check the files again.' :
          'Saved listing loaded.');
        if (stayed) restorePreparationControl(origin, top);
      };
      const back = () => leavePreparation(editor.contains(doc.activeElement));
      async function continueToMail(pair: CapturedAttachments, stillHere?: () => boolean) {
        const owner = editor.querySelector<HTMLButtonElement>('[data-packet-focus="continue-to-gmail"]');
        if (!owner || editor.hidden || !stillHere?.() ||
            !ownsPreparation() || checking || captured || !sameResult()) return;
        if (pair.packet.operation.goalId !== scope.goalId || pair.packet.operation.vacancyId !== scope.vacancyId ||
            !pair.packet.reviewed.source.browserObservation ||
            !exactCapture(retained, pair.packet.reviewed.source.browserObservation)) return;
        const attempt = ++invitation;
        inspection.cancelPreparationRead?.();
        const top = owner.getBoundingClientRect().top;
        const waiting = waitingHere();
        update('Checking the linked listing and reviewed documents…');
        const currentSource = async () => ownsInspection() && sameResult() &&
          (await currentCapture()) === 'current' && ownsInspection() && sameResult();
        const ownsInvitation = () => attempt === invitation && ownsPreparation() &&
          !!stillHere?.() && !captured;
        let confirmed = false;
        try {
          if (await currentSource() && ownsInvitation()) {
            const fresh = await readCapturedAttachments(pair.packet);
            if (ownsInvitation() && sameCapturedAttachments(pair, fresh) && await refresh(false) && ownsInvitation()) {
              confirmed = await currentSource();
            }
          }
        } catch { /* An incomplete read cannot make the cached pair current. */ }
        const stayed = waiting();
        if (!ownsInvitation()) return;
        if (!confirmed || !sameResult()) {
          await leavePreparation(stayed, true);
          return;
        }
        if (!stayed) { update('Saved listing loaded.'); return; }
        const intent: CapturedMailIntent = { origin: 'goal', review: structuredClone(pair) };
        const target = mailTarget(intent, goal.id);
        if (!target) return;
        localCapturedReturn = {
          current: currentSource,
          restore(confirmed, waiting) {
            if (!ownsPreparation()) return;
            if (!confirmed || !sameResult()) {
              void leavePreparation(waiting, true);
              return;
            }
            editor.hidden = false;
            editor.inert = false;
            update('Saved listing loaded.');
            if (waiting && owner.isConnected && editor.contains(owner)) {
              restorePreparationControl(owner, top);
            }
          },
        };
        captured = { intent, target, phase: 'waiting', message: 'Checking the saved session…', basis: null, busy: false };
        editor.hidden = true;
        editor.inert = true;
        panel.insertBefore(capturedArea, saved);
        draw();
        focusWorkspaceControl(capturedArea.querySelector<HTMLElement>('h2')!);
        beginCaptured();
      }
      try {
        const instance: Pick<ListingPreparation, 'dispose' | 'holdsWords' | 'nothingEntered'> = kind === 'assessment'
          ? mountVacancyAssessment(editor, scope, back, undefined,
            options.registerPacket && { register: options.registerPacket })
          : mountApplicationPacket(editor, scope, back, undefined, undefined,
            { origin: 'goal', listing: retained, goalTitle: goal.title }, (pair, stillHere) => void continueToMail(pair, stillHere), undefined, options.profile,
            undefined, options.registerPacket && { register: options.registerPacket });
        if (!ownsPreparation()) {
          instance.dispose();
          return;
        }
        mounted = instance;
        visit.holdsWords = instance.holdsWords;
        visit.nothingEntered = instance.nothingEntered;
      } catch {
        if (!ownsPreparation()) return;
        retirePreparation(inspection);
        refuse('changed', true);
        return;
      }
      draw();
    }
    const assess = button('Assess for this goal', 'browser-assess-' + retained.commitReceiptId, () => { void prepare('assessment', assess); });
    const packet = button('Prepare or reopen CV and letter', 'browser-packet-' + retained.commitReceiptId, () => { void prepare('packet', packet); }, true);
    for (const control of [assess, packet]) {
      control.setAttribute('aria-label', control.textContent + ' for ' + retained.payload.title +
        ', from your browser, reference ' + retained.commitReceiptId);
    }
    const preparation = preparationActions(inspection, packet, assess);
    body.append(contents);
    listingApplicationHistory(inspection, retained, contents, () => {
      contents.remove();
      preparation.retire();
    });
  }

  function manualPreparation(inspection: ListingInspection, listing: ManualListing) {
    const body = inspection.body;
    const contents = el('div');
    contents.append(...Array.from(body.childNodes));
    const prepare = (kind: 'assessment' | 'packet', origin: HTMLButtonElement) => {
      if (!alive || listingInspection !== inspection || inspection.preparation ||
        !inspection.actions.contains(origin) || origin.hidden || contents.hidden ||
        !shownVacancies().some(row => sameSummary(inspection.item, row))) return;
      const top = origin.getBoundingClientRect().top;
      const editor = el(kind === 'packet' ? 'div' : 'section', undefined, 'vacancy-search');
      let mounted: { dispose(): void } | undefined;
      const visit: ListingPreparation = {
        kind: kind === 'packet' ? 'manual-packet' : 'embedded', editor, dispose: () => mounted?.dispose(),
      };
      inspection.preparation = visit;
      contents.hidden = true;
      preparation.show(false);
      if (kind === 'packet') {
        editor.classList.add('agent-manual-packet');
        saved.hidden = true;
        saved.after(editor);
      } else {
        body.append(editor);
      }
      const scope = { goalId: goal.id, vacancyId: 'manual:' + listing.listingId };
      const expected = { listing, goalTitle: goal.title };
      const back = () => {
        if (!alive || listingInspection !== inspection || inspection.preparation !== visit) return;
        if (!shownVacancies().some(row => sameSummary(inspection.item, row))) {
          if (kind === 'packet') invalidateInspection(editor);
          else backToResults(inspection);
          return;
        }
        retirePreparation(inspection);
        contents.hidden = false;
        preparation.show(true);
        restorePreparationControl(origin, top);
      };
      const instance: Pick<ListingPreparation, 'dispose' | 'takePersonalWording' | 'requestLeave' | 'holdsWords'> = kind === 'assessment'
        ? mountVacancyAssessment(editor, scope, back, createAssessmentAdapter(undefined, expected),
          options.registerPacket && { register: options.registerPacket })
        : mountEnteredApplication(editor, scope, back, expected, options.profile,
          options.registerPacket && { register: options.registerPacket });
      // Initial focus can synchronously close the session before mounting returns.
      if (inspection.preparation === visit) {
        mounted = instance;
        if (instance.takePersonalWording) visit.takePersonalWording = instance.takePersonalWording;
        if (instance.requestLeave) visit.requestLeave = instance.requestLeave;
        visit.holdsWords = instance.holdsWords;
      } else instance.dispose();
    };
    const assess = button('Assess for this goal', 'manual-assess-' + listing.listingId, () => prepare('assessment', assess));
    const packet = button('Prepare application packet', 'manual-packet-' + listing.listingId, () => prepare('packet', packet), true);
    packet.addEventListener('keydown', preventRepeatedPacketOpen);
    for (const control of [assess, packet])
      control.setAttribute('aria-label', control.textContent + ' for ' + listing.title + ', entered manually, listing ' + listing.listingId);
    const preparation = preparationActions(inspection, packet, assess);
    body.append(contents);
  }

  function vacancySource(item: AgentVacancy) {
    if (manualListingId(item.id)) return 'Entered manually';
    return item.provider === 'Browser' || item.id.startsWith('browser:') ? 'From your browser' : item.provider;
  }

  function browserReference(item: AgentVacancy) {
    return item.id.startsWith('browser:') ? item.id.split(':')[1] : undefined;
  }

  function savedResult(item: AgentVacancy, selected: boolean) {
    const record = el('article', undefined, 'agent-vacancy');
    record.dataset.focusContext = '';
    const listingId = manualListingId(item.id);
    const browser = item.provider === 'Browser' || item.id.startsWith('browser:');
    const source = vacancySource(item);
    const reference = listingId ?? browserReference(item) ?? item.id;
    const heading = el('div', undefined, 'agent-vacancy-identity');
    const when = el('time', listingId || browser ? savedTime(item.observedAt) : item.observedAt);
    when.title = item.observedAt;
    when.dateTime = item.observedAt;
    const caption = el('p', source + ' · ', 'saved-caption');
    caption.append(when);
    const title = el('h4', item.title);
    const employer = el('p', item.employer ?? (listingId ? 'Employer not entered.' : 'Employer unknown'));
    heading.append(title, employer, caption);
    const identifier = el('p', 'Reference ' + reference, 'saved-caption');
    record.append(heading);
    const options: HTMLButtonElement[] = [];
    if (listingId || browser) {
      const label = listingId ? 'View saved listing' : 'View browser listing';
      const inspect = button(label, 'saved-listing-' + item.id, () => { void inspectListing(item, inspect); });
      options.push(inspect);
    }
    if (selected) heading.append(el('p', 'Selected for this session', 'agent-state'));
    else if (!listingId) {
      options.push(button('Use ' + item.title, 'vacancy-' + item.id,
        () => change({ kind: 'record_vacancy_search', vacancyId: item.id }), false, !usable()));
    }
    if (options.length) record.append(actions(...options));

    function distinguish(peers: AgentVacancy[]) {
      const duplicate = peers.some(other => other.id !== item.id && other.title === item.title && other.provider === item.provider);
      if (duplicate && !identifier.parentNode) caption.after(identifier);
      else if (!duplicate) identifier.remove();
      for (const control of options) {
        const inspect = control.dataset.agentFocus === 'saved-listing-' + item.id;
        const description = inspect ? ' for ' + item.title + ', ' + source.toLowerCase() : ', ' + source;
        const suffix = duplicate ? (inspect ? ', listing ' : ', reference ') + reference : '';
        const name = control.textContent + description + suffix;
        if (control.getAttribute('aria-label') !== name) control.setAttribute('aria-label', name);
      }
    }
    return { item, selected, record, title, employer, distinguish, row: el('li') };
  }

  const retainedHeading = el('h3', 'Selected outside these results');
  let displayed: ReturnType<typeof savedResult>[] = [];
  let lastRows = '';
  let earlierSelection: HTMLParagraphElement | null = null;
  function clearEarlierSelection() {
    earlierSelection?.remove();
    earlierSelection = null;
  }

  function showEarlierSelection(selection: Selection, words: string, backward: boolean) {
    clearEarlierSelection();
    const text = el('span', words);
    text.dir = 'auto';
    earlierSelection = el('p', undefined, 'agent-earlier-selection');
    earlierSelection.append(el('strong', 'Selected from earlier results'), text);
    savedItems.before(earlierSelection);
    const passage = text.firstChild!;
    selection.setBaseAndExtent(passage, backward ? words.length : 0, passage, backward ? 0 : words.length);
  }

  // Measure just before drawing, after any reading or scrolling while the
  // request was pending. A removed row can reappear as a shorter quotation.
  function rememberVisiblePassage() {
    const viewport = doc.defaultView;
    const selection = doc.getSelection();
    if (!viewport || !selection || selection.rangeCount !== 1 || selection.isCollapsed) return;
    function lines() {
      if (selection?.rangeCount !== 1 || selection.isCollapsed) return [];
      const range = selection.getRangeAt(0);
      if (!savedItems.contains(range.commonAncestorContainer) &&
        !earlierSelection?.contains(range.commonAncestorContainer)) return [];
      return Array.from(range.getClientRects?.() ?? []).filter(rect => rect.width > 0 && rect.height > 0);
    }
    const before = lines();
    const top = viewport.visualViewport?.offsetTop ?? 0;
    const bottom = top + (viewport.visualViewport?.height ?? viewport.innerHeight);
    const visible = before.findIndex(line => line.bottom > top && line.top < bottom);
    if (visible < 0) return;
    const owner = doc.activeElement;
    const action = owner instanceof HTMLElement && savedItems.contains(owner) ? owner.dataset.agentFocus : undefined;
    const priorPassage = earlierSelection;
    const words = selection.toString();
    const locate = before[0].top < top && before[before.length - 1].bottom > bottom
      ? visibleResultText(selection.getRangeAt(0), words, top, bottom) : undefined;
    return () => {
      const active = doc.activeElement;
      const fallback = action && !owner?.isConnected && (active === savedHeading ||
        active instanceof HTMLElement && savedItems.contains(active) && active.dataset.agentFocus === action);
      if (!words || (owner !== active && !fallback) || selection.toString() !== words) return;
      const after = lines();
      if (!after.length) return;
      const line = after[Math.min(visible, after.length - 1)];
      const anchored = locate?.(selection.getRangeAt(0));
      let shift = anchored ?? line.top - before[visible].top;
      // Show a new quotation with its source. For long passages keep the
      // visible line, without recentering on a later refresh.
      if (earlierSelection && earlierSelection !== priorPassage) {
        const box = earlierSelection.getBoundingClientRect();
        const clearance = 10;
        if (box.height > 0 && box.height + 2 * clearance <= bottom - top) {
          shift = Math.min(box.top - top - clearance, Math.max(box.bottom - bottom + clearance, shift));
        } else if (anchored === undefined) {
          // Wrapping and row controls can change the number of rectangles.
          // Preserve the last visible words when the start is above the window.
          const end = before[before.length - 1].bottom;
          shift = before[0].top < top && end > top && end <= bottom
            ? after[after.length - 1].bottom - end
            : line.top - Math.min(bottom - line.height, Math.max(top, before[visible].top));
        }
      }
      if (Math.abs(shift) > 1) viewport.scrollTo({ top: viewport.scrollY + shift, behavior: 'instant' });
    };
  }

  function selectedRecords(range: Range) {
    return displayed.filter(({ record }) => range.intersectsNode(record)).map(({ record }) => record);
  }

  // Selection offsets on a list describe positions between its old children.
  // Carry a boundary with the article it encloses when that article moves.
  function rememberResultSelection() {
    const selection = doc.getSelection();
    if (!selection || selection.rangeCount !== 1 || selection.isCollapsed ||
      !selection.anchorNode || !selection.focusNode ||
      !(savedItems.contains(selection.anchorNode) || savedItems.contains(selection.focusNode))) return;
    const range = selection.getRangeAt(0);
    const backward = selection.focusNode === range.startContainer && selection.focusOffset === range.startOffset;
    const words = savedItems.contains(selection.anchorNode) && savedItems.contains(selection.focusNode)
      ? selection.toString() : '';
    const original = selectedRecords(range);
    function endpoint(node: Node, offset: number) {
      const start = node === range.startContainer && offset === range.startOffset;
      let child: Node | null = node.childNodes[offset - (start ? 0 : 1)];
      if (child === matches) child = start ? matches.firstChild : matches.lastChild;
      if (child === retained) child = retained.lastChild;
      const item = displayed.find(({ record, row }) => child === row || child === record);
      if (item) return { node: item.record, offset: start ? 0 : item.record.childNodes.length };
      return { node, offset };
    }
    function valid({ node, offset }: ReturnType<typeof endpoint>) {
      return node.isConnected && offset <= (node instanceof CharacterData ? node.length : node.childNodes.length);
    }
    const anchor = endpoint(selection.anchorNode, selection.anchorOffset);
    const focus = endpoint(selection.focusNode, selection.focusOffset);
    // Equal text on a replacement listing is not the person's original range.
    const stillSelected = () => {
      if (!selection.rangeCount || selection.toString() !== words) return false;
      const current = selection.getRangeAt(0);
      if (backward !== (selection.focusNode === current.startContainer && selection.focusOffset === current.startOffset)) return false;
      const records = selectedRecords(current);
      return original.length === records.length && original.every((record, i) => record === records[i]);
    };
    return () => {
      if (words && stillSelected()) return;
      if (valid(anchor) && valid(focus) &&
        (selection.anchorNode !== anchor.node || selection.anchorOffset !== anchor.offset ||
          selection.focusNode !== focus.node || selection.focusOffset !== focus.offset)) {
        selection.setBaseAndExtent(anchor.node, anchor.offset, focus.node, focus.offset);
      }
      if (words && !stillSelected()) showEarlierSelection(selection, words, backward);
    };
  }

  function showSavedRows(state: AgentSnapshot) {
    const choice = selected(state);
    const rows = state.vacancies.slice(0, 20);
    const rowKey = JSON.stringify([rows, choice]);
    if (lastRows !== rowKey) {
      lastRows = rowKey;
      const all = shownVacancies();
      const active = doc.activeElement;
      const keep = active instanceof HTMLElement && savedItems.contains(active) ? active.dataset.agentFocus : undefined;
      if (displayed.find(entry => entry.selected)?.item.id !== choice?.id) clearEarlierSelection();
      const restoreSelection = rememberResultSelection();
      const previous = displayed.slice();
      displayed = all.map(item => {
        const chosen = item.id === choice?.id;
        const index = previous.findIndex(entry => sameSummary(entry.item, item) && entry.selected === chosen);
        const entry = index < 0 ? savedResult(item, chosen) : previous.splice(index, 1)[0];
        entry.distinguish(all);
        return entry;
      });
      const matching = displayed.slice(0, rows.length).map(({ row, record }) => {
        if (record.parentNode !== row) row.append(record);
        return row;
      });
      const outside = displayed[rows.length];
      reconcileChildren(matches, matching);
      reconcileChildren(retained, outside ? [retainedHeading, outside.record] : []);
      matches.hidden = rows.length === 0;
      retained.hidden = !outside;
      if (keep && !listingInspection && active !== doc.activeElement) {
        const next = Array.from(savedItems.querySelectorAll<HTMLElement>('[data-agent-focus]'))
          .find(node => node.dataset.agentFocus === keep);
        focusWithoutMovingReadingPosition(next ?? savedHeading);
      }
      restoreSelection?.();
    }
    for (const use of savedItems.querySelectorAll<HTMLButtonElement>('[data-agent-focus^="vacancy-"]')) block(use, !usable());
  }

  // A slow search can finish while someone is copying its visible status.
  // Keep the selected text node, including the direction of the selection.
  // Its replacement carries the current message and any new focus.
  type EarlierMessageHold = 'focus' | 'selection';
  const earlierMessages = new Map<HTMLElement, EarlierMessageHold | undefined>();
  function readingMessage(node: HTMLElement) {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed) return false;
    for (let i = 0; i < selection.rangeCount; i++) {
      if (selection.getRangeAt(i).intersectsNode(node)) return true;
    }
    return false;
  }
  function releaseEarlierMessages() {
    if (earlierSelection && !readingMessage(earlierSelection)) clearEarlierSelection();
    const selecting = doc.getSelection()?.isCollapsed === false;
    for (const [item, hold] of earlierMessages) {
      const wasFocused = doc.activeElement === item;
      if ((wasFocused && (hold === 'focus' || (hold === 'selection' && selecting))) || readingMessage(item)) continue;
      earlierMessages.delete(item);
      item.remove();
      if (wasFocused && alive) focusWithoutMovingReadingPosition(outcome.hidden ? searchButton : outcome);
    }
  }
  doc.addEventListener('selectionchange', releaseEarlierMessages);
  function keepEarlierMessage(node: HTMLElement, hold?: EarlierMessageHold) {
    const label = el('strong', 'Earlier status · ');
    let earlier = node;
    if (node.localName === 'h4') {
      // Move the existing words out of the heading and restore both ends of
      // the selection. Moving even the same text nodes can collapse a range.
      const selection = doc.getSelection();
      const anchor = selection?.anchorNode, focus = selection?.focusNode;
      const anchorOffset = selection?.anchorOffset ?? 0, focusOffset = selection?.focusOffset ?? 0;
      const wasFocused = doc.activeElement === node;
      earlier = el('p', undefined, 'agent-earlier-status');
      earlier.tabIndex = node.tabIndex;
      earlier.append(label, ...node.childNodes);
      node.replaceWith(earlier);
      if (wasFocused) focusWithoutMovingReadingPosition(earlier);
      const start = anchor === node ? earlier : anchor, end = focus === node ? earlier : focus;
      if (start?.isConnected && end?.isConnected) {
        selection?.setBaseAndExtent(start, anchor === node ? anchorOffset + 1 : anchorOffset,
          end, focus === node ? focusOffset + 1 : focusOffset);
      }
    } else {
      earlier.prepend(label);
    }
    earlier.className = 'agent-earlier-status';
    earlierMessages.set(earlier, hold);
    if (hold) {
      earlier.addEventListener('focusout', () => queueMicrotask(releaseEarlierMessages), { once: true });
    }
  }
  function showMessage<T extends HTMLElement>(node: T, message: string) {
    if (node.textContent !== message && readingMessage(node)) {
      const next = node.cloneNode(false) as T;
      node.before(next);
      keepEarlierMessage(node);
      node = next;
    }
    if (node.textContent !== message) node.textContent = message;
    node.hidden = !message;
    return node;
  }

  function drawSavedResults(focusResult = false) {
    const state = snapshot;
    block(searchButton, !usable());
    terms.readOnly = activePersonalPreparation();
    block(terms, activePersonalPreparation());
    saved.hidden = opportunitiesParked() || (!state && !openSavedSearch);
    block(chooseSource, !state);
    sourceOptions.hidden = !state || !view.choosingSource;
    if (!state) {
      // Direct arrival can accept typing while the original session is still
      // being checked. No results or alternate source actions are available yet.
      savedItems.hidden = response.hidden = true;
      updateSavedJump();
      return;
    }
    if (!listingInspection) savedItems.hidden = response.hidden = false;
    const feedback = savedSearchFeedback;
    const pending = feedback?.kind === 'loading';
    const failed = feedback?.kind === 'failed' || feedback?.kind === 'unconfirmed';
    const searched = feedback?.kind === 'complete' || feedback?.kind === 'advanced' || state.vacancies.length > 0 ||
      state.events.some(event => event.kind === 'vacancies_searched') ||
      state.turns.some(turn => turn.entries.some(entry => entry.kind === 'tool_result' &&
        typeof entry.result === 'object' && entry.result !== null && 'kind' in entry.result &&
        entry.result.kind === 'search_saved_vacancies'));
    const confirm = feedback?.kind === 'unconfirmed' || (pending && feedback.replaying);
    const retry = confirm ? [checkSearch, retrySearchRequest]
      : failed && (!current || (feedback.kind === 'failed' && feedback.checkFirst)) ? [checkSearch]
      : failed || (pending && feedback.retrying) ? [retrySearch]
      : !pending && searched && !state.vacancies.length ? [editSearch] : [];
    const active = doc.activeElement;
    const held = active && recoveryActions.contains(active);
    if (retry.length !== recoveryActions.childElementCount || retry.some((node, i) => recoveryActions.children[i] !== node)) {
      recoveryActions.replaceChildren(...retry);
    }
    block(retrySearch, !usable() || pending);
    block(retrySearchRequest, !canRetrySearch());
    block(checkSearch, reading || mutating);
    recoveryActions.hidden = !retry.length;
    savedHeading.hidden = !searched && !failed && !pending;
    const tag = pending ? 'p' : 'h4';
    let loadingToRemove: HTMLElement | undefined;
    if (outcome.localName !== tag) {
      const message = resultMessage(tag);
      if (readingMessage(outcome)) {
        outcome.before(message);
        keepEarlierMessage(outcome);
      } else if (active === outcome) {
        // Keep the waiting node mounted until either the result takes focus
        // or a reader who took over moves away of their own accord.
        outcome.after(message);
        if (focusResult) loadingToRemove = outcome;
        else keepEarlierMessage(outcome, doc.getSelection()?.isCollapsed === false ? 'selection' : 'focus');
      } else {
        outcome.replaceWith(message);
      }
      outcome = message;
    }
    outcome = showMessage(outcome, failed ? feedback.message : pending ? searchingSavedVacancies
      : searched ? savedMatchCount(Math.min(20, state.vacancies.length)) : '');
    prior = showMessage(prior, (failed || pending) && state.vacancies.length ? 'Previous search results' : '');
    resultTerm = showMessage(resultTerm, feedback?.kind === 'advanced' ? laterSessionResults
      : feedback?.kind === 'unconfirmed' && !feedback.checked ? 'Check the saved session before retrying the same search.'
      : feedback && feedback.terms ? (failed ? 'Search attempted · ' : pending ? 'Searching for · ' : 'Results for · ') + feedback.terms
      : searched && feedback?.kind === 'complete' ? recentSavedVacancies : '');
    response.dataset.state = failed ? 'failed' : pending ? 'checking' : 'ready';
    savedItems.setAttribute('aria-busy', String(pending));
    showSavedRows(state);
    updateSavedJump();
    if (focusResult && !saved.hidden) {
      const firstTitle = matches.hidden ? undefined : displayed[0]?.title;
      focusWorkspaceControl(outcome, retry[0] ?? firstTitle ?? response);
    }
    loadingToRemove?.remove();
    if (held && !saved.hidden && active !== doc.activeElement && doc.activeElement === doc.body) {
      focusWithoutMovingReadingPosition(retry[0] ?? searchButton);
    }
  }

  function drawAssessment(state: AgentSnapshot) {
    const research = el('section', undefined, 'agent-selected-work');
    const choice = selected(state);
    if (!choice) return research;
    const assessment = state.assessment?.vacancyId === choice.id ? state.assessment : null;
    const header = el('header');
    header.dataset.focusContext = '';
    const heading = el('h3', 'Assessment for the selected vacancy');
    heading.id = 'agent-assessment';
    heading.dataset.agentFocus = 'chosen-assessment';
    heading.tabIndex = -1;
    research.setAttribute('aria-labelledby', heading.id);
    const identity = el('div', undefined, 'agent-assessment-identity');
    identity.id = 'agent-assessment-identity';
    identity.append(el('strong', choice.title), el('p',
      [choice.employer, vacancySource(choice), savedTime(choice.observedAt)].filter(Boolean).join(' · '), 'saved-caption'));
    const reference = browserReference(choice);
    if (reference) identity.append(el('p', 'Reference ' + reference, 'saved-caption'));
    const assess = button('Check saved assessment', 'check-assessment',
      () => change({ kind: 'assess_vacancy', vacancyId: choice.id }), false, !usable());
    const open = exitButton('Open listing assessment', 'open-assessment', departure(() => options.assess(choice.id)));
    for (const control of [heading, assess, open]) control.setAttribute('aria-describedby', identity.id);
    header.append(heading, identity, actions(assess, open));
    research.append(header);
    if (assessment?.needsReview) research.append(el('p', 'The selected vacancy needs an assessment review.', 'supporting'));
    for (const item of assessment?.findings ?? []) {
      const finding = el('article', undefined, 'agent-record');
      const outcome = { match: 'Match', gap: 'Gap', unknown: 'Unknown' };
      finding.append(el('h4', item.criterion + ' · ' + outcome[item.outcome]), facts([
        ['Expected', item.expected], ['Observed', item.observed ?? 'Unknown'],
        ['Evidence source', item.origin], ['Reason', item.reason],
        ...(item.quote ? [['Evidence quote', item.quote] as [string, string]] : []),
        ...(item.followUp ? [['Next check', item.followUp] as [string, string]] : []),
      ]));
      research.append(finding);
    }
    research.append(createNeverApply(doc, { goalId: goal.id, vacancyId: choice.id, label: choice.title }));
    return research;
  }

  let assessmentContent = '';
  function updateAssessment() {
    const choice = selected();
    const content = JSON.stringify([choice, snapshot?.assessment]);
    // A search can finish while the reader is selecting evidence on this page.
    // Reuse the actual findings and controls as long as their source is unchanged.
    if (content !== assessmentContent) {
      assessmentContent = content;
      preserveFocus(selectedWork, () => {
        if (snapshot && choice) selectedWork.replaceChildren(drawAssessment(snapshot));
        else selectedWork.replaceChildren();
      }, savedHeading.hidden ? searchButton : savedHeading);
    }
    const assess = selectedWork.querySelector<HTMLButtonElement>('[data-agent-focus="check-assessment"]');
    if (assess) block(assess, !usable());
  }

  function drawPacket(state: AgentSnapshot) {
    const parent = section('Application materials', 'agent-materials');
    const choice = selected(state);
    const isCaptured = !!choice && state.context.selectedVacancyId === choice.id && capturedVacancy(choice);
    const campaign = options.campaignPacket && actions(exitButton('Review campaign documents', 'open-campaign-packet', departure(options.campaignPacket)));
    if (!isCaptured && campaign) parent.append(campaign);
    const packet = state.packet?.vacancyId === choice?.id ? state.packet : null;
    if (!choice) { parent.append(el('p', 'Select a saved vacancy to prepare materials.', 'supporting')); return parent; }
    if (!isCaptured && (choice.provider === 'Browser' || choice.id.startsWith('browser:'))) {
      parent.append(el('p', 'The selected Browser listing could not be confirmed. Check the saved session before preparing documents.', 'supporting'));
      return parent;
    }
    const versionChoice = el('p', packet?.version
      ? 'Selected reviewed version ' + packet.version + ' for ' + choice.title + '.'
      : 'Choose a reviewed version for ' + choice.title + '.', 'supporting');
    parent.append(versionChoice);
    if (packet) parent.append(el('p', packet.facts.length + (packet.facts.length === 1 ? ' confirmed fact' : ' confirmed facts')));
    const key = packetViewKey(state);
    const open = exitButton(isCaptured ? 'Prepare or reopen CV and letter' : 'Open application packet', 'open-packet', departure(() => {
      if (!snapshot || key !== packetViewKey(snapshot)) return;
      const currentChoice = selected(snapshot);
      if (!currentChoice) return;
      if (isCaptured) {
        if (!usable()) return;
        const currentPacket = snapshot.packet?.vacancyId === currentChoice.id ? snapshot.packet : null;
        options.packet(currentChoice.id, structuredClone({ origin: 'agent' as const, vacancy: currentChoice, packet: currentPacket }));
      } else options.packet(currentChoice.id);
    }), isCaptured, isCaptured && !usable());
    const reference = isCaptured ? browserReference(choice) : undefined;
    if (reference) {
      versionChoice.id = 'agent-packet-version-choice';
      const identifier = el('p', 'Reference ' + reference, 'saved-caption');
      identifier.id = 'agent-packet-reference';
      parent.append(identifier);
      open.setAttribute('aria-describedby', versionChoice.id + ' ' + identifier.id);
    }
    parent.append(actions(open));
    if (isCaptured && campaign) parent.append(campaign);
    return parent;
  }

  function applicationAction(label: string, key: string, run: () => void, primary = false, eligible = true, permitted = usable) {
    const action = button(label, key, () => { if (eligible && permitted()) run(); }, primary, !eligible || !permitted());
    // Temporary session locks can change independently of the reviewed
    // evidence. Never lift an account, packet or delivery restriction here.
    if (eligible) action.dataset.requiresSession = '';
    return action;
  }
  function drawReviewForm(parent: HTMLElement, binding: string, capturedReview = false) {
    if (!dirtyMail()) mailDraft.binding = binding;
    const account = el('select');
    account.id = 'agent-account';
    const none = el('option', 'Choose a connected Gmail account');
    none.value = '';
    account.append(none);
    for (const item of choices.accounts) {
      const option = el('option', item.label);
      option.value = item.generation;
      account.append(option);
    }
    account.value = choices.accounts.some(item => item.generation === mailDraft.accountGeneration) ? mailDraft.accountGeneration : '';
    account.addEventListener('change', () => {
      if (mailDraft.accountGeneration && account.value !== mailDraft.accountGeneration &&
          (mailDraft.recipient || mailDraft.subject || mailDraft.body)) {
        account.value = choices.accounts.some(item => item.generation === mailDraft.accountGeneration) ? mailDraft.accountGeneration : '';
        const message = 'Choose the original account or clear your draft before choosing a different account.';
        if (capturedReview) capturedNotice(message); else setStatus(message);
        return;
      }
      if (mailDraft.binding !== binding || mailDraft.accountGeneration !== account.value) noteMailEdit();
      mailDraft.binding = binding;
      mailDraft.accountGeneration = account.value;
    });
    const recipient = el('input');
    recipient.id = 'agent-recipient';
    recipient.type = 'email';
    recipient.value = mailDraft.recipient;
    const subject = el('input');
    subject.id = 'agent-subject';
    subject.maxLength = 180;
    subject.value = mailDraft.subject;
    const body = el('textarea');
    body.id = 'agent-message';
    body.maxLength = 4000;
    body.value = mailDraft.body;
    function editMail(key: 'recipient' | 'subject' | 'body', value: string) {
      if (mailDraft.binding !== binding || mailDraft[key] !== value) noteMailEdit();
      mailDraft.binding = binding;
      mailDraft[key] = value;
    }
    recipient.addEventListener('input', () => editMail('recipient', recipient.value));
    subject.addEventListener('input', () => editMail('subject', subject.value));
    body.addEventListener('input', () => editMail('body', body.value));
    const campaign = options.view.campaignMail;
    parent.append(field('Gmail account', account), field(campaign ? 'Application email published on the vacancy' : 'Recipient email', recipient), field('Subject', subject),
      field('Message', body), actions(applicationAction('Review application', 'review-application', () => {
        if (capturedReview ? !exactCaptured() : !snapshot || currentMailBinding(snapshot) !== binding) return;
        const selectedAccount = choices.accounts.find(choice => choice.generation === account.value);
        if (!selectedAccount) { setStatus('Choose the Gmail account for this application.'); account.focus(); return; }
        if (!recipient.value.trim() || !recipient.validity.valid) { setStatus('Enter one recipient email address.'); recipient.focus(); return; }
        if (!subject.value.trim()) { setStatus('Enter an email subject.'); subject.focus(); return; }
        if (!body.value.trim()) { setStatus('Enter a message for the recipient.'); body.focus(); return; }
        const action: MailReviewAction = { kind: 'review_application', accountId: selectedAccount.id,
          accountGeneration: selectedAccount.generation, recipient: recipient.value.trim(), subject: subject.value,
          body: body.value, ...(campaign && ('campaignId' in campaign.packet ? { campaignPacket: campaign.packet } : { pantaPacket: campaign.packet })) };
        Object.assign(mailDraft, { binding, accountGeneration: selectedAccount.generation,
          recipient: recipient.value, subject: subject.value, body: body.value });
        if (capturedReview) void reviewCaptured(action, selectedAccount);
        else change(action);
      }, true, true, capturedReview ? capturedUsable : usable), button('Clear application draft', 'clear-application-draft', () => {
        if (mutating || (capturedReview && captured?.busy)) return;
        clearMail();
        mailDraft.binding = binding;
        account.value = recipient.value = subject.value = body.value = '';
        if (capturedReview) {
          syncCapturedReturn();
          capturedNotice('The application draft was cleared.');
        } else setStatus('The application draft was cleared.');
      })));
  }
  function syncCapturedReturn() {
    const back = capturedControls.querySelector<HTMLButtonElement>('[data-agent-focus="return-captured-mail"]');
    if (!captured || !back) { returnHelp.hidden = true; return; }
    const editing = dirtyMail();
    const unrelated = editing && mailDraft.binding !== requestedMailBinding();
    const retainOther = unrelated && localCapturedReturn !== null;
    returnHelp.hidden = !editing;
    if (editing) {
      updateText(returnHelp, mailDraft.binding === requestedMailBinding()
        ? 'Read either file above without leaving your draft. Finish or clear the draft before returning to the document editor.'
        : retainOther ? 'An unsent draft for other materials will stay in this session when returning to the documents.'
          : 'An unsent draft belongs to other materials. Resolve it in Applications before leaving this session.');
      back.setAttribute('aria-describedby', returnHelp.id);
    } else back.removeAttribute('aria-describedby');
    block(back, (editing && !retainOther) || captured.busy || captured.phase === 'uncertain-use' || captured.phase === 'uncertain-review');
  }
  let capturedControlKey = '';
  let capturedFormKey = '';
  function drawCapturedMail() {
    const flow = captured;
    if (!flow) return;
    if (!capturedIdentity.hasChildNodes() && flow.target) {
      const saved = flow.intent.review.packet;
      const observation = saved.reviewed.source.browserObservation!;
      capturedIdentity.append(facts([
        ['Requested vacancy', flow.target.title], ['Employer', flow.target.employer ?? 'Unknown'],
        ['Reviewed version', String(saved.version)], ['Saved', saved.savedAt],
      ]));
      const receipt = el('details');
      receipt.append(el('summary', 'Listing and file details'), facts([
        ['Listing', observation.payload.source.originalUrl], ['Capture receipt', observation.commitReceiptId],
        ['Capture operation', observation.operationId], ['Capture SHA-256', observation.payloadSha256],
        ['Saved packet', saved.operation.operationId],
      ]));
      capturedIdentity.append(el('h3', 'Word attachments'),
        el('p', 'Read the saved wording here. Word may lay out the pages differently.', 'supporting'));
      const words = saved.reviewed.documents;
      for (const [index, file] of flow.intent.review.attachments.entries()) {
        const document = el('details', undefined, 'agent-attachment');
        document.append(el('summary', file.name + ' · ' + file.bytes.toLocaleString() + ' bytes'));
        for (const paragraph of index === 0 ? words.cv : words.letter)
          document.append(el(paragraph.style === 'body' ? 'p' : 'h4', paragraph.text));
        capturedIdentity.append(document);
        receipt.append(facts([[file.name + ' SHA-256', file.sha256]]));
      }
      capturedIdentity.append(receipt);
    }
    updateText(capturedStatus, flow.message);
    const currentChoice = selected();
    const currentPacket = snapshot?.packet;
    const choiceDescription = currentChoice ? 'Current selection · ' + currentChoice.title + ' · ' +
      (currentChoice.employer ?? 'Unknown employer') + ' · ' + currentChoice.id +
      (currentPacket?.version ? ' · Reviewed version ' + currentPacket.version : '') : 'No vacancy selected.';
    updateText(capturedCurrent, choiceDescription);
    const controlKey = JSON.stringify([flow.phase, flow.busy, dirtyMail() && mailDraft.binding === requestedMailBinding()]);
    if (capturedControlKey !== controlKey) {
      capturedControlKey = controlKey;
      preserveFocus(capturedControls, () => {
        const controls: HTMLButtonElement[] = [];
        if (flow.phase === 'offer') controls.push(button('Use these reviewed documents', 'use-captured-mail', () => void useCaptured(true), true, flow.busy),
          capturedReturnButton('Cancel', 'cancel-captured-mail', flow.busy));
        else {
          if (flow.phase === 'uncertain-use' || flow.phase === 'uncertain-review')
            controls.push(button('Check reviewed documents', 'check-captured-mail', () => void checkCaptured(), true, flow.busy));
          controls.push(capturedReturnButton('Return to saved documents', 'return-captured-mail', flow.busy));
        }
        if (!flow.busy && (flow.phase === 'blocked' || flow.phase === 'reviewed' || flow.phase === 'uncertain-review') && dirtyMail() && mailDraft.binding === requestedMailBinding()) {
          controls.push(button('Clear held mail draft', 'clear-captured-draft', () => { clearMail(); draw(); }));
        }
        capturedControls.replaceChildren(...controls);
      }, capturedArea.querySelector<HTMLElement>('h2')!);
    }
    syncCapturedReturn();
    const showForm = flow.phase === 'ready' && exactCaptured();
    const held = (!showForm || !choices.accounts.length) && dirtyMail() && mailDraft.binding === requestedMailBinding();
    const formKey = JSON.stringify([showForm, accountRead, choices.accounts, held]);
    if (capturedFormKey !== formKey) {
      capturedFormKey = formKey;
      preserveFocus(capturedForm, () => {
        capturedForm.replaceChildren();
        if (held) {
          const draft = el('details', undefined, 'agent-held-email');
          draft.append(el('summary', 'Read your unsent draft for these documents'), facts([
            ['Recipient', mailDraft.recipient], ['Subject', mailDraft.subject], ['Message', mailDraft.body],
          ]));
          capturedForm.append(draft);
        }
        if (showForm && choices.accounts.length) {
          capturedForm.append(el('h3', 'Write your email'), el('p', 'Preparing an email does not send it. Review the application first.', 'supporting'));
          drawReviewForm(capturedForm, requestedMailBinding()!, true);
        } else if (showForm) {
          const guidance = accountRead === 'pending' ? 'Checking your Gmail accounts…'
            : accountRead === 'unavailable' ? 'Kareero could not check your Gmail accounts. Choose Check session to try again.'
            : held ? 'Your email is still here. Choose Check session when your original account is available.'
            : 'Open Connections to connect a Gmail account before reviewing this application.';
          const notice = el('p', guidance, 'supporting');
          notice.setAttribute('role', 'status');
          capturedForm.append(notice);
          if (held) {
            capturedForm.append(actions(button('Clear held mail draft', 'clear-captured-draft', () => { clearMail(); capturedFormKey = ''; draw(); })));
          } else if (accountRead === 'available') {
            if (localCapturedReturn) {
              capturedForm.append(el('p', 'Return to your saved documents and close the packet before opening Connections.', 'supporting'));
            } else {
              capturedForm.append(actions(exitButton('Go to Connections', 'captured-connections', opener => { if (canLeave()) options.connections(opener); }, true)));
            }
          }
        }
      }, capturedArea.querySelector<HTMLElement>('h2')!);
    }
    for (const action of capturedForm.querySelectorAll<HTMLElement>('[data-requires-session]')) block(action, !capturedUsable());
  }

  function drawFollowup(parent: HTMLElement, item: AgentApplication) {
    const note = el('textarea');
    note.id = 'agent-followup-note-' + item.id;
    const reminder = el('input');
    reminder.id = 'agent-reminder-' + item.id;
    reminder.type = 'date';
    const draft = followupDrafts.get(item.id);
    note.value = draft?.note ?? item.followup?.note ?? '';
    reminder.value = draft?.reminderOn ?? item.followup?.reminderOn ?? '';
    const edit = () => followupDrafts.set(item.id, { note: note.value, reminderOn: reminder.value });
    note.addEventListener('input', edit);
    reminder.addEventListener('input', edit);
    parent.append(field('Follow-up note', note), field('Local reminder date', reminder),
      actions(applicationAction('Save follow-up', 'save-followup-' + item.id, () => change({
        kind: 'save_followup', applicationId: item.id, note: note.value, reminderOn: reminder.value || null,
      }))));
  }
  function clearHeldMail() {
    if (mutating || captured?.busy || captured?.phase === 'uncertain-use' || captured?.phase === 'uncertain-review') return;
    clearMail();
    applications = undefined;
    if (captured) capturedNotice('The held application draft was cleared. Return to the documents to make a fresh choice.');
    else setStatus('The held application draft was cleared.');
    draw();
  }
  function heldMailDraft(parent: HTMLElement) {
    const details = el('details');
    details.append(el('summary', 'Read unfinished application draft'), facts([
      ['Recipient', mailDraft.recipient], ['Subject', mailDraft.subject], ['Message', mailDraft.body],
    ]));
    parent.append(el('p', 'An unfinished application is held with its original materials. Read or clear that draft before leaving this session.', 'supporting'),
      details, actions(button('Clear held mail draft', 'clear-held-mail', clearHeldMail)));
  }
  function applicationForm(state: AgentSnapshot) {
    const parent = section('Applications', 'agent-applications');
    // A packet page leads here when it names an application of this goal.
    parent.querySelector('h2')!.dataset.agentFocus = 'applications-heading';
    if (options.gmailApprovals) {
      parent.append(actions(exitButton('Manage Gmail approvals', 'open-gmail-approvals', departure(options.gmailApprovals))));
    }
    const choice = selected(state);
    const packet = state.packet?.vacancyId === choice?.id ? state.packet : null;
    const campaign = options.view.campaignMail;
    const packetSelected = !!campaign || !!packet?.operationId;
    const binding = currentMailBinding(state);
    if (captured) {
      if (dirtyMail() && mailDraft.binding !== requestedMailBinding()) heldMailDraft(parent);
      parent.append(applicationList);
      return parent;
    }
    if (campaign) {
      parent.append(el('p', 'Selected campaign packet for ' + campaign.title + '.', 'supporting'));
      vacancyCheck(parent, campaign.packet, 'form', campaign.title);
      parent.append(actions(button('Clear campaign packet', 'clear-campaign-mail', () => {
        if (dirtyMail()) { setStatus('Clear your application draft before choosing other materials.'); return; }
        delete options.view.campaignMail;
        clearMail();
        draw();
      })));
    }
    if (dirtyMail() && mailDraft.binding !== binding) {
      heldMailDraft(parent);
    } else if (packetSelected && choices.accounts.length) drawReviewForm(parent, binding);
    else {
      parent.append(el('p', packetSelected ? 'Connect a Gmail account to review an application.' :
        'Choose a reviewed packet version to prepare an application.', 'supporting'));
      if (dirtyMail()) heldMailDraft(parent);
    }
    parent.append(applicationList);
    return parent;
  }

  const applicationList = el('div');
  const replyHistory = createReplyHistory(applicationList, {
    goalId: goal.id, makeId: options.makeId, pending: view.pendingReplies ??= new Map(),
    snapshot: () => snapshot, usable, canCheck: () => alive && !mutating,
    redraw: () => draw(),
    async run(request, checking) {
      if (!alive || request.goalId !== goal.id || mutating) return { ok: false, code: 'unavailable' };
      mutating = true;
      draw();
      let result: AgentResult;
      try {
        result = checking ? await adapter.read(goal.id) : await updateSession({
          requestId: request.requestId, expectedRevision: request.expectedRevision,
          mutation: { command: 'update_goal_agent_session', action: request.action },
        });
      } catch {
        result = { ok: false, code: checking ? 'unavailable' : 'unconfirmed' };
      }
      mutating = false;
      if (!alive) return { ok: false, code: 'unconfirmed' };
      if (result.ok) {
        if (result.value.goalId !== goal.id || result.value.revision < request.expectedRevision) {
          result = { ok: false, code: 'unconfirmed' };
        } else {
          apply(result.value);
        }
      } else if (result.code === 'stale_revision' || result.code === 'request_conflict') {
        current = false;
      }
      draw();
      return result;
    },
  });
  const storageNotice = el('p', 'Kareero could not check the send-attempt record on this device.', 'supporting');
  type ApplicationRow = {
    item: AgentApplication;
    held: boolean;
    packetOperation: string | null;
    connected: boolean;
    heldCapturedReview: boolean;
  };
  const updateApplications = listRows<ApplicationRow>(applicationList,
    row => [row, revokeId === row.item.id, submittingApplication === row.item.id, sendStorageUnavailable,
      askedAboutEmployer === row.item.id,
      // The form above holds the check for the chosen packet, so choosing redraws.
      options.view.campaignMail?.packet.assessmentId ?? null],
    ({ item, held, packetOperation, connected, heldCapturedReview }) => {
      const reviewed = item.review;
      const record = el('article', undefined, 'agent-record');
      const applicationHeading = el('h3', reviewed.vacancyTitle);
      applicationHeading.tabIndex = -1;
      applicationHeading.dataset.agentFocus = 'application-' + item.id;
      let status = deliveryState[item.status];
      if (item.status === 'approved' && submittingApplication === item.id) status = 'Submitting the approved application…';
      else if (item.status === 'approved' && held) status = 'Submission unconfirmed. Check the saved session before continuing.';
      const stateLabel = el('p', status, 'agent-state');
      stateLabel.id = 'agent-application-status-' + item.id;
      applicationHeading.setAttribute('aria-describedby', stateLabel.id);
      const neverApply = createNeverApply(doc, {
        goalId: goal.id, vacancyId: reviewed.vacancyId, recipient: reviewed.recipient, label: reviewed.vacancyTitle,
      });
      record.append(applicationHeading, stateLabel, facts([
        ['Gmail account', reviewed.accountLabel], ['Recipient', reviewed.recipient], ['Subject', reviewed.subject],
        ...(!item.receipt ? [['Message', reviewed.body] as [string, string]] : []),
        ['Reviewed packet version', String(reviewed.packetVersion)],
        ...(reviewed.campaignMail ? [
          ['Publication', reviewed.campaignMail.sourceUrl], ['Published application instructions', reviewed.campaignMail.excerpt],
          ['Campaign packet', reviewed.campaignMail.packet.operation.packetVersionId],
        ] as [string, string][] : []),
      ]));
      const files = el('ul');
      for (const attachment of reviewed.attachments) {
        const label = attachment.name + ' · ' + attachment.bytes + ' bytes';
        files.append(el('li', reviewed.campaignMail || reviewed.vacancyId.startsWith('browser:') ? label + ' · SHA-256 ' + attachment.sha256 : label));
      }
      if (item.receipt) {
        const proof = el('details', undefined, 'agent-submitted-message');
        const summary = el('summary', 'Submitted message and attachments');
        summary.dataset.agentFocus = 'submitted-message-' + item.id;
        proof.append(summary, facts([['Message', reviewed.body]]), el('h4', 'Attachments'), files);
        record.append(proof);
      } else record.append(el('h4', 'Attachments'), files);
      // One check for one vacancy: the draft form above already shows it for its packet.
      if (reviewed.campaignMail && (item.status === 'review' || item.status === 'approved')) {
        const packet = reviewed.campaignMail.packet;
        if (packet.assessmentId !== options.view.campaignMail?.packet.assessmentId) {
          vacancyCheck(record, packet, item.id, reviewed.vacancyTitle);
        }
      }
      if (item.receipt) {
        record.append(facts([['Acceptance recorded', item.receipt.settledAt], ['Provider reference', item.receipt.providerRef]]),
          el('p', 'Recipient delivery remains unknown.', 'supporting'), replyHistory.open(item),
          el('h4', 'Follow-up and reminder'));
        drawFollowup(record, item);
      } else if (item.status === 'review') {
        const exact = (!!reviewed.campaignMail || reviewed.packetOperationId === packetOperation) && connected && !heldCapturedReview;
        record.append(actions(applicationAction('Approve this application', 'approve-' + item.id,
          () => change({ kind: 'approve_application', applicationId: item.id, reviewDigest: item.reviewDigest }), false, exact)));
      } else if (item.status === 'approved' && item.mandateId) {
        drawApproval(record, item, item.mandateId, held, connected && !heldCapturedReview);
      } else if (item.status === 'sending' || item.status === 'uncertain') {
        record.append(actions(applicationAction('Check this attempt', 'check-attempt-' + item.id,
          () => start({ command: 'reconcile_goal_agent_application', applicationId: item.id }))),
        el('p', 'Checking keeps the original attempt. With Gmail send-only access, the outcome can remain unconfirmed.', 'supporting'));
      }
      if (askedAboutEmployer === item.id) {
        record.append(createEmployerAnswer(doc, { goalId: goal.id, vacancyId: reviewed.vacancyId }));
      }
      record.append(neverApply);
      return record;
    });

  function drawApproval(record: HTMLElement, item: AgentApplication, mandateId: string, held: boolean, accountReady: boolean) {
    if (revokeId === item.id) {
      const confirm = applicationAction('Confirm revocation', 'confirm-revoke-' + item.id, () => {
        revokeId = null;
        change({ kind: 'revoke_application', applicationId: item.id, mandateId });
      }, true);
      record.append(el('p', 'Revocation prevents a send that has not been claimed.', 'supporting'), actions(confirm,
        button('Keep approval', 'keep-approval-' + item.id, () => { revokeId = null; draw(); focusKey('revoke-' + item.id); })));
      return;
    }
    const submitting = submittingApplication === item.id;
    const send = held && !submitting
      ? button('Check saved application state', 'check-fenced-' + item.id, () => void refresh(true))
      : applicationAction(submitting ? 'Submitting application…' : 'Send approved application', 'send-' + item.id,
        () => start({ command: 'send_goal_agent_application', applicationId: item.id, mandateId }), true,
        !submitting && !sendStorageUnavailable && accountReady);
    record.append(actions(send, applicationAction('Revoke approval', 'revoke-' + item.id, () => {
      revokeId = item.id; draw(); focusKey('confirm-revoke-' + item.id);
    })));
  }

  function focusKey(key: string) {
    const target = Array.from(panel.querySelectorAll<HTMLElement>('[data-agent-focus]')).find(node => node.dataset.agentFocus === key);
    if (target && opportunitiesParked() && saved.contains(target)) return false;
    target?.focus();
    return !!target;
  }
  const plan = section('Plan', 'agent-plan');
  const planList = el('ol', undefined, 'agent-plan');
  const emptyPlan = el('p', 'No plan steps have been recorded for this goal.', 'supporting');
  plan.append(planList, emptyPlan);
  type PlanStep = AgentSnapshot['plan'][number];
  function destination(step: PlanStep) {
    return step.id === 'assessment' && !selected() ? planLinks.search : planLinks[step.id];
  }
  function updateText(node: Element, value: string) {
    if (node.textContent !== value) node.textContent = value;
  }
  const updatePlan = listRows<PlanStep>(planList, step => step.id, step => {
    const item = el('li');
    const link = el('a');
    link.dataset.agentFocus = 'plan-' + step.id;
    link.addEventListener('click', event => {
      event.preventDefault();
      const target = doc.getElementById(link.hash.slice(1));
      if (opportunitiesParked() && saved.contains(target)) return;
      target?.focus();
    });
    item.append(el('strong'), el('span', undefined, 'agent-state'), el('p'), link);
    return item;
  }, (item, step) => {
    updateText(item.querySelector('strong')!, step.label);
    updateText(item.querySelector('span')!, ' · ' + planState[step.status]);
    updateText(item.querySelector('p')!, step.detail);
    const link = item.querySelector('a')!;
    const [target, label] = destination(step);
    updateText(link, label);
    if (link.getAttribute('href') !== '#' + target) link.href = '#' + target;
  });
  const activity = el('details', undefined, 'agent-section');
  const events = el('ol');
  activity.append(el('summary', 'Activity on this goal'), events);
  const updateEvents = listRows<AgentSnapshot['events'][number]>(events, item => item,
    item => el('li', item.detail + ' · ' + item.createdAt));
  let materials: { key: string; node: HTMLElement } | undefined;
  let applications: { key: string; node: HTMLElement } | undefined;

  function drawWork(state: AgentSnapshot) {
    updatePlan(state.plan);
    planList.hidden = !state.plan.length;
    emptyPlan.hidden = !!state.plan.length;
    updateEvents(state.events);
    const choice = selected(state);
    const packet = state.packet?.vacancyId === choice?.id ? state.packet : null;
    const packetKey = packetViewKey(state);
    if (materials?.key !== packetKey) materials = { key: packetKey, node: drawPacket(state) };
    if (choice && capturedVacancy(choice)) {
      const open = materials.node.querySelector<HTMLElement>('[data-agent-focus="open-packet"]');
      if (open) block(open, !usable());
    }

    // A change to a previous attempt can block Send without invalidating
    // a later draft or follow-up on a different application.
    const applicationKey = JSON.stringify([currentMailBinding(state), options.view.campaignMail, choices.accounts, !!captured]);
    if (applications?.key !== applicationKey) {
      applications = { key: applicationKey, node: applicationForm(state) };
    }
    updateApplications(state.applications.map(item => ({
      item, held: item.status === 'approved' && fenced(item.id),
      heldCapturedReview: !!captured?.attempt && !captured.attempt.existing.includes(item.id) && captured.phase !== 'reviewed',
      packetOperation: item.status === 'review' ? packet?.operationId ?? null : null,
      connected: (item.status === 'review' || item.status === 'approved') && choices.accounts.some(account =>
        account.id === item.review.accountId && account.generation === item.review.accountGeneration),
    })));
    if (sendStorageUnavailable && storageNotice.parentNode !== applicationList.parentNode) applicationList.before(storageNotice);
    for (const action of applications.node.querySelectorAll<HTMLElement>('[data-requires-session]')) {
      block(action, !usable());
    }
    const sections = [plan, materials.node, applications.node];
    if (state.events.length) sections.push(activity);
    reconcileChildren(work, sections);
    replyHistory.render(state);
    listingInspection?.applicationHistory?.render();
  }

  function draw(focusSearchResult = false) {
    if (!alive) return;
    const restorePassage = rememberVisiblePassage();
    if (captured && !captured.busy && ((captured.phase === 'offer' && captured.basis !== capturedBasis()) ||
      (captured.phase === 'ready' && !exactCaptured()))) {
      captured.phase = 'blocked';
      capturedNotice('The saved session changed. Return to the saved documents and make a fresh choice.');
    }
    refreshControls(false);
    drawHistory();
    drawSavedResults(focusSearchResult);
    const inspection = listingInspection;
    const preparation = inspection?.preparation;
    if (inspection && preparation && !inspection.browserPersonal) {
      const absent = 'This listing is not in the current results. What you typed stays open.';
      if (shownVacancies().some(row => sameSummary(inspection.item, row))) {
        if (inspection.message.textContent === absent) inspection.message.textContent = 'Saved listing loaded.';
      } else if (preparation.holdsWords?.()) updateText(inspection.message, absent);
      else invalidateInspection(preparation.kind === 'manual-packet' ? preparation.editor : detail);
    }
    updateAssessment();
    preserveFocus(recovery, () => {
      recovery.replaceChildren();
      const request = retryLocal;
      if (request) recovery.append(actions(button('Retry the same local action', 'retry-local',
        () => { if (current && !mutating && retryLocal === request) void perform(request); }, false, !current || mutating || activePersonalPreparation())));
    }, check);
    preserveFocus(work, () => {
      if (snapshot) drawWork(snapshot);
      else work.replaceChildren();
    }, check);
    drawCapturedMail();
    // A pending request may be the first successful read on returning from
    // an inbox. The slower passive read must not restore the action twice.
    // Settings can restore its own focus before this read completes. The
    // pending Browser choice still has to match before we use its packet.
    if (snapshot && current && (view.returnFocus || view.returnPacketVacancy)) {
      const key = view.returnFocus;
      cancelHistoryReturn?.();
      const returnedPacket = view.returnPacketVacancy;
      const currentChoice = selected(snapshot);
      const matches = !returnedPacket || !!currentChoice && sameSummary(returnedPacket, currentChoice);
      if (!matches) {
        if (view.handback?.kind === 'use_reviewed_packet') delete view.handback;
        setStatus(changedBrowserChoiceWarning);
      }
      delete view.returnPacketVacancy;
      delete view.returnFocus;
      if (matches && key && doc.activeElement === title) focusKey(key);
    }
    restorePassage?.();
  }

  if (view.pendingSearch) void performSearch(view.pendingSearch.request, view.pendingSearch);
  draw();
  if (view.returnFocus === 'connections') { focusKey('connections'); delete view.returnFocus; }
  void refresh(false);
  void loadChoices();
  return { canLeave: (from?: Element | null) => canLeave(from), dispose() {
    alive = false;
    referenceRegistration?.dispose();
    if (listingInspection) closeInspection();
    searchKeys.abort();
    releaseSearchKeys();
    cancelSearchFocus?.();
    cancelHistoryReturn?.();
    doc.removeEventListener('selectionchange', releaseEarlierMessages);
    clearEarlierSelection();
    position.dispose();
    if (poll !== null) clearTimeout(poll);
    host.replaceChildren();
  } };
}
