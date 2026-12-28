import {
  pageCheckNames,
  requiredChecks,
  type AdmissionCheck,
  type AdmissionContinuation,
  type AdmissionRefusal,
  type AdmissionRequest,
  type AttemptReadback,
  type CheckState,
  type Decision,
  type DecisionReadback,
  type DecisionRequest,
  type DisplayPage,
  type DisplayTextEvidence,
  type EvidenceKey,
  type TextEvidence,
  type Finding,
  type InspectionService,
  type PageCheck,
  type PageEvidence,
  type PageSet,
  type PositionOrder,
  type PositionReservation,
  type PositionVisit,
  type PositionWrite,
  type ResumePosition,
  type SavedBinding,
  type SettledDecisionReadback,
  type UnresolvedReason,
} from './saved-cv-inspection-contract';

interface DocumentReturn {
  binding: SavedBinding;
  returnFocus: () => HTMLElement | null;
  returnHeading: () => HTMLElement | null;
  onBack: () => void;
}

export interface SavedPageSource {
  readOnly: { request: AdmissionRequest; evidence: EvidenceKey; textEvidence: TextEvidence };
  service: Pick<InspectionService, 'check' | 'readPage' | 'readText'>;
}

export type SavedPageReader = SavedPageSource | {
  readOnly: SavedPageSource['readOnly'];
  controlledMetadata: {
    pages: PageSet & { render: PageSet['render'] & { artifactManifestDigest: string } };
    reservationDigest: string;
  };
  service: Pick<InspectionService, 'check' | 'readPage'>;
};

type PageOptions = DocumentReturn & SavedPageReader & {
  pendingAdmission?: never;
  refusedAdmission?: never;
  makeId?: never;
};

interface InspectionOptions extends DocumentReturn {
  readOnly?: never;
  service: InspectionService;
  /** A submitted intent recovered by the entry adapter for this exact saved binding. */
  pendingAdmission?: AdmissionRequest;
  /** A definite admission refusal retained by the entry adapter until an exact Check resolves it. */
  refusedAdmission?: AdmissionRefusal;
  makeId: () => string;
}

interface ConcernDraft {
  position: ResumePosition;
  open: boolean;
  unfinished: boolean;
  reason: string;
  recovery: string;
  submitted?: DecisionRequest;
}

interface ReadablePage extends Omit<DisplayPage, 'imageData'> {
  image: HTMLImageElement | null;
}

type ImageProblem = { kind: 'display' | 'image' | 'timeout' }
  | { kind: 'geometry'; width: number; height: number; expectedWidth: number; expectedHeight: number };
type PageImageResult = { kind: 'loaded'; image: HTMLImageElement } | ImageProblem;
type PageProblem = { kind: 'evidence' | 'read-timeout' } | (ImageProblem & { text: string });

interface PageQualification {
  display: ReadablePage | null;
  problem: PageProblem | null;
}

interface PositionIntent {
  position: ResumePosition;
  operationId: string;
  observedRevision: number;
  visit: PositionVisit;
  sequence: number;
  scope: string;
  revision: number | null;
  canceled: boolean;
}

type PositionReadback = Pick<AttemptReadback, 'position' | 'positionRevision'>;

const pageEvidenceTimeout = 5_000;
const positionReservationTimeout = 5_000;
const maxPositionRevision = 0xffff_ffff;

const stageNames = {
  admitted: 'Admitted before launch',
  rendering: 'Rendering',
  text_compared: 'Text compared',
  pages_ready: 'Page evidence recorded',
};

const endReasons = {
  render_failed: 'Conversion failed.',
  timed_out: 'Conversion timed out.',
  interrupted: 'Inspection was interrupted.',
  custody_unconfirmed: 'The original saved file or its provenance could not be verified.',
  evidence_unavailable: 'Render evidence is unavailable.',
};

const reasons: Record<UnresolvedReason, string> = {
  binding_unconfirmed: 'The exact saved binding could not be verified.',
  inspection_state_unreadable: 'The original inspection could not be read.',
  admission_ambiguous: 'The original admission could not be uniquely verified.',
  operation_unobserved: 'The original operation could not be confirmed.',
  changed_intent: 'The operation did not match the submitted intent.',
  attempt_already_exists: 'This version already has an inspection attempt.',
  cleanup_unconfirmed: 'Exit or containment has not been confirmed.',
  retry_unavailable: 'This attempt is unavailable for Retry.',
  predecessor_unconfirmed: 'The winning Retry and its predecessor could not be verified.',
  attempt_fenced: 'This attempt has ended.',
  evidence_unconfirmed: 'The exact evidence could not be verified.',
  configuration_unavailable: 'The original render configuration is unavailable.',
  revision_changed: 'Page checks or findings changed before the decision settled.',
  review_incomplete: 'The required checks or evidence are incomplete.',
  decision_pending: 'An earlier decision is awaiting confirmation.',
};

const states: Record<CheckState, string> = {
  completed: 'Completed',
  problem: 'Problem',
  unverified: 'Unverified',
};

const terminalDecisionRefusals = new Set<UnresolvedReason>([
  'attempt_fenced', 'evidence_unconfirmed', 'revision_changed', 'review_incomplete', 'inspection_state_unreadable',
]);

let viewCount = 0;
let visitSequence = 0;
const positionReservations = new WeakMap<Document, Map<string, Promise<PositionReservation | null>>>();
const localVisits = new WeakMap<Document, Map<string, Pick<PositionIntent, 'visit' | 'sequence'>>>();

function forgetLocalVisit(doc: Document, intent: PositionIntent) {
  const visits = localVisits.get(doc);
  if (visits?.get(intent.scope)?.visit.id === intent.visit.id) visits.delete(intent.scope);
}

function reservePosition(doc: Document, service: InspectionService, binding: SavedBinding, intent: PositionIntent,
  canReserve: () => boolean) {
  let reservations = positionReservations.get(doc);
  if (!reservations) positionReservations.set(doc, reservations = new Map());
  const queue = reservations;
  const { operationId, position, observedRevision, scope, visit, sequence } = intent;
  let visits = localVisits.get(doc);
  if (!visits) localVisits.set(doc, visits = new Map());
  if (sequence < (visits.get(scope)?.sequence ?? 0)) {
    return Promise.resolve<PositionReservation>({ outcome: 'refused', reason: 'revision_changed' });
  }
  visits.set(scope, { visit, sequence });
  const reservation = Promise.resolve(queue.get(scope)).then(() => {
    if (!canReserve()) return null;
    return new Promise<PositionReservation | null>(resolve => {
      const deadline = performance.now() + positionReservationTimeout;
      const timer = setTimeout(() => resolve(null), positionReservationTimeout);
      const finish = (reply: PositionReservation | null) => {
        clearTimeout(timer);
        if (reply?.outcome === 'reserved') {
          const { order: issued, retiredPredecessor } = reply;
          const revision = issued?.revision;
          const order = { operationId, revision, visitId: visit.id };
          const expected = { outcome: 'reserved', position, order,
            ...(retiredPredecessor === undefined ? {} : { retiredPredecessor }) };
          const recovered = retiredPredecessor && same(retiredPredecessor, {
            operationId, revision: revision - 1,
            ...(retiredPredecessor.visitId === undefined ? {} : { visitId: retiredPredecessor.visitId }),
          }) && retiredPredecessor.revision > observedRevision
            && (retiredPredecessor.visitId === undefined
              || (validId(retiredPredecessor.visitId) && retiredPredecessor.visitId !== visit.id));
          if (!Number.isInteger(revision) || revision <= observedRevision || revision > maxPositionRevision
            || (retiredPredecessor !== undefined && !recovered)
            || (!visit.predecessorId && revision !== observedRevision + 1 && !recovered)
            || !same(reply, expected)) reply = null;
        }
        resolve(performance.now() < deadline ? reply : null);
      };
      void Promise.resolve().then(() => service.reservePosition(binding, position, operationId, observedRevision, visit))
        .then(finish).catch(() => finish(null));
    });
  });
  queue.set(scope, reservation);
  return reservation.finally(() => {
    if (queue.get(scope) === reservation) queue.delete(scope);
  });
}

// The wire records contain only closed, acyclic JSON values.
function same(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (typeof left !== 'object' || !left || typeof right !== 'object' || !right) return false;
  const keys = Object.keys(left);
  return keys.length === Object.keys(right).length && keys.every(key =>
    Object.hasOwn(right, key) && same(Reflect.get(left, key), Reflect.get(right, key)));
}

function samePositionScope(current: AttemptReadback | null, incoming: AttemptReadback) {
  return !!(current?.evidenceCurrent && incoming.evidenceCurrent && current.pages && incoming.pages
    && same(current.request, incoming.request) && same(current.pages, incoming.pages));
}

function verifiedDisplay(value: DisplayPage | null, manifest: PageEvidence, position: ResumePosition): value is DisplayPage {
  return !!value && same(value.key, position.page) && same(value.evidence, position.evidence)
    && value.width === manifest.width && value.height === manifest.height
    && (value.imageData === null || /^data:image\/(?:png|jpeg|webp);base64,[A-Za-z0-9+/]+={0,2}$/.test(value.imageData));
}

function decisionRequest(value: SettledDecisionReadback): DecisionRequest {
  return value.outcome === 'committed' ? value.decision.request : value.request;
}

function containsPage(pages: PageSet, key: PageEvidence['key']) {
  return pages.pages.some(page => same(page.key, key));
}

function resumePage(set: PageSet, position: ResumePosition | null) {
  if (!position) return set.pages[0];
  if (same(position.evidence, set.key)) return set.pages.find(page => same(position.page, page.key));
}

function validId(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= 160 && !/[^A-Za-z0-9_-]/.test(value);
}

function validDigest(value: unknown): value is string {
  return typeof value === 'string' && value.length === 64 && !/[^0-9a-f]/.test(value);
}

function validFinding(finding: Finding, pages: PageSet): boolean {
  if (!finding || !validId(finding.id) || !Object.hasOwn(states, finding.state)
    || typeof finding.reason !== 'string' || !finding.reason.trim()
    || typeof finding.recovery !== 'string' || !finding.recovery.trim()
    || typeof finding.checkName !== 'string' || !finding.checkName.trim()
    || !Array.isArray(finding.expectedPassages)
    || !finding.expectedPassages.every(passage => typeof passage === 'string')) return false;
  const location = finding.location;
  if (location?.kind === 'page') return containsPage(pages, location.page);
  if (location?.kind === 'section') return typeof location.section === 'string' && !!location.section.trim();
  return location?.kind === 'unverified';
}

function validDecisionRequest(request: DecisionRequest, pages: PageSet, binding: SavedBinding): boolean {
  return !!request && validId(request.operationId)
    && same(request.binding, binding) && same(request.evidence, pages.key)
    && Number.isInteger(request.settlementRevision) && request.settlementRevision >= 0
    && (same(request.disposition, { kind: 'reviewed' }) || (request.disposition?.kind === 'incomplete'
      && validFinding(request.disposition.finding, pages) && request.disposition.finding.state !== 'completed'));
}

function validDecision(decision: Decision, pages: PageSet): boolean {
  if (!decision || decision.pageCount !== pages.pages.length
    || !same(decision.request?.evidence, pages.key)
    || typeof decision.reviewer?.name !== 'string' || !decision.reviewer.name.trim()
    || typeof decision.reviewer.time !== 'string' || !Number.isFinite(Date.parse(decision.reviewer.time))
    || !Array.isArray(decision.checks) || !Array.isArray(decision.findings)) return false;
  const checked = new Set<string>();
  for (const check of decision.checks) {
    if (!check || !containsPage(pages, check.page) || !Object.hasOwn(states, check.state)
      || !requiredChecks(check.page.ordinal, pages.pages.length).includes(check.kind)) return false;
    checked.add(`${check.page.ordinal}:${check.kind}`);
  }
  if (checked.size !== decision.checks.length || decision.findings.some(finding => !validFinding(finding, pages))
    || new Set(decision.findings.map(finding => finding.id)).size !== decision.findings.length) return false;
  const disposition = decision.request.disposition;
  if (disposition?.kind === 'incomplete') {
    return disposition.finding?.state !== 'completed' && decision.findings.some(finding => same(finding, disposition.finding));
  }
  return disposition?.kind === 'reviewed' && pages.textMatches && pages.coverageComplete
    && decision.checks.every(check => check.state === 'completed')
    && decision.findings.every(finding => finding.state === 'completed')
    && pages.pages.every(({ key }) => requiredChecks(key.ordinal, pages.pages.length).every(kind =>
      checked.has(`${key.ordinal}:${kind}`)));
}

function matchesDecisionProgress(decision: Decision, current: AttemptReadback): boolean {
  if (decision.request.settlementRevision !== current.settlementRevision) return true;
  if (!same(decision.checks, current.checks)) return false;
  const findings = [...current.findings];
  const disposition = decision.request.disposition;
  if (disposition.kind === 'incomplete') {
    const index = findings.findIndex(finding => finding.id === disposition.finding.id);
    if (index < 0) findings.push(disposition.finding);
    else findings[index] = disposition.finding;
  }
  return same(decision.findings, findings);
}

export function mountSavedCvInspection(host: HTMLElement, options: InspectionOptions) {
  return mountDocument(host, options);
}

function confirmedPageSource(options: PageOptions): boolean {
  const { request, evidence, textEvidence: text } = options.readOnly;
  if (!request || !evidence || !text || !same(request.binding, options.binding)
    || !validId(request.operationId) || !validId(evidence.attemptId)
    || text.attemptId !== evidence.attemptId || text.inputDigest !== options.binding.contentDigest
    || text.outputDigest !== evidence.outputDigest || text.comparisonDigest !== evidence.comparisonDigest) return false;
  if (!('controlledMetadata' in options)) return true;
  const metadata = options.controlledMetadata;
  const pages = metadata?.pages;
  const manifest = pages?.render?.artifactManifestDigest;
  const fonts = pages?.render?.effectiveFonts;
  return !!pages && same(request.intent, { action: 'start' }) && validDigest(metadata.reservationDigest)
    && same(pages.key, evidence) && validDigest(manifest)
    && 'artifactManifestDigest' in text && text.artifactManifestDigest === manifest
    && validDigest(text.orderedTextDigest) && validDigest(text.outputDigest) && validDigest(text.comparisonDigest)
    && validDigest(evidence.coverageDigest) && validDigest(evidence.pageSetDigest)
    && validDigest(pages.render.configurationDigest) && pages.render.outputFormat === 'pdf'
    && text.matches === true && pages.textMatches === true && pages.coverageComplete === true
    && Array.isArray(fonts) && fonts.length <= 64
    && ['regular', 'bold'].every(role => fonts.some(font => font?.role === role))
    && Array.isArray(pages.pages) && pages.pages.length > 0 && pages.pages.length <= 128
    && pages.pages.every((page, index) => page?.key?.ordinal === index + 1
      && validDigest(page.key.imageDigest) && validDigest(page.key.textDigest)
      && Number.isSafeInteger(page.width) && page.width > 0 && Number.isSafeInteger(page.height) && page.height > 0);
}

/** Viewing an earlier export exposes no admission or review handle. */
export function mountSavedCvPages(host: HTMLElement, options: PageOptions) {
  if (!options.readOnly || !confirmedPageSource(options)) throw new Error('Unconfirmed saved page source');
  const { dispose } = mountDocument(host, options);
  return { dispose };
}

function mountDocument(host: HTMLElement, options: InspectionOptions | PageOptions) {
  const { service } = options;
  const readOnly = options.readOnly && structuredClone(options.readOnly);
  const controlled = 'controlledMetadata' in options ? structuredClone(options.controlledMetadata) : undefined;
  const writer = options.readOnly ? null : options.service;
  function makeId() {
    if (!options.makeId) throw new Error('Viewing saved pages cannot start an operation.');
    return options.makeId();
  }
  const binding = structuredClone(options.binding);
  const doc = host.ownerDocument;
  const scope = `saved-cv-inspection-${++viewCount}`;
  const panel = doc.createElement('section');
  const heading = doc.createElement('h1');
  heading.textContent = readOnly ? 'Saved CV pages' : 'Inspect exported CV';
  if (readOnly) panel.className = 'saved-cv-pages';
  heading.id = `${scope}-heading`;
  heading.tabIndex = -1;
  panel.setAttribute('aria-labelledby', heading.id);
  const status = doc.createElement('p');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-live', 'polite');
  status.setAttribute('aria-atomic', 'true');
  const navigation = doc.createElement('div');
  const body = doc.createElement('div');
  const metadata = doc.createElement('p');
  metadata.textContent = `${binding.filename} · Version ${binding.fileVersionId}`;
  panel.append(heading, metadata);
  if (readOnly) paragraph(panel, 'Viewing these pages does not record a review.');
  panel.append(status, navigation, body);
  host.replaceChildren(panel);
  if (canMoveFocus()) heading.focus();

  let disposed = false;
  let focusChanges = 0;
  let windowFocusChanges = 0;
  const focusChanged = () => { focusChanges++; };
  const windowFocusChanged = () => { windowFocusChanges++; focusChanged(); };
  panel.addEventListener('focusout', focusChanged);
  doc.defaultView?.addEventListener('blur', windowFocusChanged);
  doc.addEventListener('visibilitychange', windowFocusChanged);
  let operationTicket = 0;
  let passiveCheckTicket: number | null = null;
  let pageReads = new AbortController();
  let pageSelection = 0;
  let pendingNavigation: Promise<ReadablePage | null> | null = null;
  let working = false;
  let readingPage = false;
  let checkingDecision = false;
  let uninspected = false;
  let admissionHeld = !!(options.pendingAdmission || options.refusedAdmission);
  let admissionMessage = '';
  let operation: AdmissionRequest | null = null;
  let disputedAdmission = options.pendingAdmission ? structuredClone(options.pendingAdmission) : null;
  let refusedAdmission = !disputedAdmission && options.refusedAdmission
    ? structuredClone(options.refusedAdmission) : null;
  let retainedReservation: AdmissionContinuation | null = null;
  let reservationState: 'held' | 'continuable' | 'fenced' = 'held';
  let continuationRefusal = disputedAdmission && options.refusedAdmission
    && same(disputedAdmission, options.refusedAdmission.request) ? options.refusedAdmission.reason : null;
  let showingWinner = false;
  let attempt: AttemptReadback | null = null;
  let displayedPage: ReadablePage | null = null;
  let displayedText: DisplayTextEvidence | null = null;
  let retainedText: HTMLElement | null = null;
  let positionProblem = false;
  let confirmedPosition: PositionReadback | null = null;
  let lastReservedPosition: PositionReadback | null = null;
  let positionIntent: PositionIntent | null = null;
  let positionMessage = '';
  let selectedFinding: Finding | null = null;
  let confirmation: string | null = null;
  let pendingDecision: DecisionRequest | null = null;
  let decisionPages: PageSet | null = null;
  let observedSettlement: SettledDecisionReadback | null = null;
  let checkedSettlement: SettledDecisionReadback | null = null;
  let zoom = 100;
  let concernDraft: ConcernDraft | null = null;
  let concernNotice = '';
  const pendingPageReads = new Map<number, Promise<PageQualification | null>>();
  const directionalPageReads = new Map<number, Promise<DisplayPage | null>>();
  let pagePresentation: { page: ReadablePage; viewport: HTMLElement; text: HTMLElement } | null = null;
  const verifiedPages = new Set<number>();
  const pageProblems = new Map<number, PageProblem>();
  let checkingRemainingPages = false;
  let coverageProgress: HTMLElement | null = null;
  let pageMessage = '';
  let decisionMessage = '';
  let uncertainPosition: { request: AdmissionRequest; position: ResumePosition; order: PositionOrder } | null = null;

  function announce(message: string) { status.textContent = message; }

  function refusalMessage() {
    if (continuationRefusal && disputedAdmission) {
      const action = disputedAdmission.intent.action === 'start' ? 'Start' : 'Retry';
      return `Continue original ${action} was refused. ${reasons[continuationRefusal]} Original operation ${disputedAdmission.operationId} remains unconfirmed.`;
    }
    if (!refusedAdmission) return '';
    const action = refusedAdmission.request.intent.action === 'retry' ? 'Retry' : 'Start';
    return `${action} was refused. ${reasons[refusedAdmission.reason]}`;
  }

  function announceInspection(message: string) {
    const decision = pendingDecision ? `Check the original review decision ${pendingDecision.operationId}.` : '';
    announce([refusalMessage(), message, concernDraftMessage(), decision].filter(Boolean).join(' '));
  }

  function displayedPosition(): ResumePosition | null {
    return displayedPage ? { page: displayedPage.key, evidence: displayedPage.evidence } : null;
  }

  function precedesNavigation(value: AttemptReadback) {
    return value.positionRevision <= (confirmedPosition?.positionRevision ?? 0)
      || (value.positionRevision === lastReservedPosition?.positionRevision
        && same(value.position, lastReservedPosition.position));
  }

  function reviewedDraftDecision() {
    const request = attempt?.decision?.request;
    return request?.disposition.kind === 'reviewed' && same(request.evidence, concernDraft?.position.evidence)
      ? request : null;
  }

  function concernDraftMessage() {
    if (!concernDraft?.unfinished) return concernNotice;
    const message = `Concern draft kept for page ${concernDraft.position.page.ordinal}.`;
    const reviewed = reviewedDraftDecision();
    if (reviewed) {
      return `${message} Review decision ${reviewed.operationId} marked this inspection Reviewed. The draft cannot be filed on this inspection.`;
    }
    if (pendingDecision) return message;
    if (!currentVisualEvidence()) return `${message} Check the page evidence before recording the concern.`;
    return same(concernDraft.position, displayedPosition()) ? message : `${message} Return to that page to finish it.`;
  }

  function reservationIdentity({ request, attemptId }: AdmissionContinuation) {
    const predecessor = request.intent.action === 'retry'
      ? ` for predecessor ${request.intent.expectedPredecessor}` : '';
    const action = request.intent.action === 'retry' ? 'Retry' : 'Start';
    return `${action} operation ${request.operationId}${predecessor}, attempt ${attemptId}`;
  }

  function paragraph(parent: HTMLElement, message: string) {
    const node = doc.createElement('p');
    node.textContent = message;
    parent.append(node);
    return node;
  }

  const controlEvidence = new WeakMap<HTMLElement, unknown>();

  function button(parent: HTMLElement, id: string, label: string, action: (control: HTMLButtonElement) => void,
    disabled = false, evidence?: unknown) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.dataset.inspectionControl = id;
    control.textContent = label;
    control.disabled = disabled;
    control.onclick = event => {
      if (!control.isConnected || control.getAttribute('aria-disabled') === 'true') {
        event.preventDefault();
        return;
      }
      action(control);
    };
    controlEvidence.set(control, evidence);
    parent.append(control);
    return control;
  }

  function canMoveFocus() {
    return panel.isConnected && doc.hasFocus() && doc.visibilityState !== 'hidden';
  }

  function captureFocus(control = doc.activeElement) {
    if (!control?.isConnected || !canMoveFocus() || !panel.contains(control) || doc.activeElement !== control) {
      return () => false;
    }
    const atActivation = focusChanges;
    return () => focusChanges === atActivation && canMoveFocus()
      && control.isConnected && doc.activeElement === control;
  }

  function usableFocusTarget(target: HTMLElement | null | undefined): target is HTMLElement {
    if (!target?.isConnected || target.matches(':disabled') || target.closest('[hidden], [inert]')) return false;
    const window = target.ownerDocument.defaultView;
    if (['hidden', 'collapse'].includes(window?.getComputedStyle(target).visibility ?? '')) return false;
    for (let ancestor: HTMLElement | null = target; ancestor; ancestor = ancestor.parentElement) {
      if (window?.getComputedStyle(ancestor).display === 'none') return false;
    }
    return true;
  }

  function bodyControl(id: string, evidence?: unknown) {
    return [...body.querySelectorAll<HTMLElement>('[data-inspection-control]')]
      .find(control => control.dataset.inspectionControl === id && same(controlEvidence.get(control), evidence));
  }

  function focusFirst(...targets: (HTMLElement | null | undefined)[]) {
    for (const target of new Set(targets)) {
      if (!usableFocusTarget(target)) continue;
      const before = doc.activeElement;
      target.focus();
      if (doc.activeElement === target || (doc.activeElement !== before && doc.activeElement !== doc.body)) return;
    }
  }

  function focusControl(id: string, evidence?: unknown) {
    if (canMoveFocus()) focusFirst(bodyControl(id, evidence), checkControl, heading);
  }

  function stillActive(ticket: number) { return !disposed && ticket === operationTicket; }
  function cancelPageReads() {
    pageReads.abort();
    pendingNavigation = null;
    pendingPageReads.clear();
    directionalPageReads.clear();
    checkingRemainingPages = false;
    pageSelection++;
  }

  function beginPageRead() {
    cancelPageReads();
    pageReads = new AbortController();
    return pageReads.signal;
  }

  function updateControlAvailability() {
    const nativeActions = ['check', 'check-current', 'editor', 'start', 'retry', 'confirm-retry', 'continue-start', 'continue-retry'];
    const results = ['reviewed', 'incomplete', 'save-incomplete'];
    for (const control of panel.querySelectorAll<HTMLButtonElement>('button[data-inspection-control]')) {
      const id = control.dataset.inspectionControl!;
      const waitsForPage = id === 'previous' || id === 'next' || control.dataset.opensPage === 'true'
        || id.startsWith('credit-') || results.includes(id);
      if ((readOnly && readingPage && id !== 'back') || (waitsForPage && (readingPage || working)) || (working && nativeActions.includes(id))
        || (id === 'check-decision' && checkingDecision)) {
        control.setAttribute('aria-disabled', 'true');
      } else {
        control.removeAttribute('aria-disabled');
      }
    }
  }

  function setWorking(value: boolean) {
    working = value;
    updateControlAvailability();
  }

  function leave() {
    const restoreFocus = canMoveFocus();
    dispose();
    options.onBack();
    if (!restoreFocus) return;
    const target = options.returnFocus();
    if (usableFocusTarget(target)) {
      target.focus();
      if (doc.activeElement === target) return;
    }
    const fallback = options.returnHeading();
    if (usableFocusTarget(fallback)) fallback.focus();
  }

  function dispose() {
    disposed = true;
    operationTicket++;
    cancelPageReads();
    panel.removeEventListener('focusout', focusChanged);
    doc.defaultView?.removeEventListener('blur', windowFocusChanged);
    doc.removeEventListener('visibilitychange', windowFocusChanged);
    panel.remove();
  }

  function canReview() {
    const set = attempt?.pages;
    return !!(attempt && set && currentVisualEvidence() && set.textMatches && set.coverageComplete
      && !admissionHeld && !pendingDecision && !concernDraft?.unfinished
      && attempt.decision?.request.disposition.kind !== 'reviewed'
      && attempt.findings.every(finding => finding.state === 'completed')
      && set.pages.every(page => requiredChecks(page.key.ordinal, set.pages.length).every(kind =>
        attempt!.checks.some(check => check.kind === kind && check.state === 'completed' && same(check.page, page.key)))));
  }

  function currentVisualEvidence() {
    return !readingPage && displayedVisualEvidence();
  }

  function displayedVisualEvidence() {
    return !!(attempt?.evidenceCurrent && displayedPage?.image && !positionProblem
      && verifiedPages.size === attempt.pages?.pages.length);
  }

  function render(focusFallback = 'check', fallbackEvidence?: unknown) {
    const active = doc.activeElement;
    const restore = canMoveFocus() && active && body.contains(active);
    const previousFocus = restore ? (active as HTMLElement).dataset.inspectionControl : undefined;
    const previousEvidence = restore ? controlEvidence.get(active as HTMLElement) : undefined;
    const openPageText = new Map([...body.querySelectorAll<HTMLElement>('details[open] > summary[data-inspection-control]')]
      .map(summary => [summary.dataset.inspectionControl, controlEvidence.get(summary)]));
    const windowAtRender = windowFocusChanges;
    const presentation = pagePresentation;
    const scroll = presentation && { left: presentation.viewport.scrollLeft, top: presentation.viewport.scrollTop };
    const selection = doc.getSelection();
    const range = presentation && selection?.anchorNode && selection.focusNode
      && presentation.text.contains(selection.anchorNode) && presentation.text.contains(selection.focusNode)
      ? { anchor: selection.anchorNode, anchorOffset: selection.anchorOffset,
        focus: selection.focusNode, focusOffset: selection.focusOffset } : null;
    retainedText = null;
    coverageProgress = null;
    if (!attempt) pagePresentation = null;
    body.replaceChildren();
    if (readOnly) {
      if (attempt) renderPages(attempt, openPageText);
    } else {
      renderInspection(openPageText);
    }
    if (presentation && scroll && pagePresentation === presentation && presentation.viewport.isConnected) {
      presentation.viewport.scrollLeft = scroll.left;
      presentation.viewport.scrollTop = scroll.top;
    }
    updateControlAvailability();
    const activeAfter = doc.activeElement;
    // Removing a focused descendant can clear DOM focus during an otherwise active render.
    if (restore && panel.isConnected && windowAtRender === windowFocusChanges
      && (!activeAfter || activeAfter === doc.body || activeAfter === active)) {
      const replacement = previousFocus ? bodyControl(previousFocus, previousEvidence) : undefined;
      focusFirst(replacement, bodyControl(focusFallback, fallbackEvidence), checkControl, heading);
    }
    if (range && pagePresentation === presentation && range.anchor.isConnected) {
      selection?.setBaseAndExtent(range.anchor, range.anchorOffset, range.focus, range.focusOffset);
    }
  }

  function renderInspection(openPageText: Map<string | undefined, unknown>) {
    const reviewAction = doc.createElement('div');
    const draftActions = doc.createElement('div');
    const updateConcernControls = () => renderConcernControls(reviewAction, draftActions);
    if (uninspected && !admissionHeld) {
      paragraph(body, 'Uninspected');
      button(body, 'start', 'Start inspection', () => {
        if (!working) void submitAdmission({ binding, operationId: makeId(), intent: { action: 'start' } });
      });
    }
    if (refusedAdmission) paragraph(body, refusalMessage());
    if (admissionMessage) paragraph(body, admissionMessage);
    if (retainedReservation && reservationState === 'continuable') {
      const continuation = retainedReservation;
      const { request } = continuation;
      const action = request.intent.action === 'start' ? 'Start' : 'Retry';
      button(body, `continue-${request.intent.action}`, `Continue original ${action}`,
        () => void submitAdmission(request, continuation), false, continuation);
    } else if (admissionHeld) {
      paragraph(body, 'Unconfirmed. Check this saved version to recover the inspection.');
    }

    if (attempt) {
      const current = attempt;
      paragraph(body, identity(current));
      if (showingWinner && !admissionHeld && !current.retryEligible
        && current.status.kind === 'ended' && current.status.cleanup !== 'unknown') {
        button(body, 'check-current', 'Check current inspection', control => void check(control, true));
      }
      if (current.status.kind === 'ended') {
        paragraph(body, endReasons[current.status.reason]);
        if (current.status.cleanup === 'unknown') paragraph(body, reasons.cleanup_unconfirmed);
      }
      if (!admissionHeld && !pendingDecision && current.retryEligible) {
        if (confirmation === current.attemptId) {
          paragraph(body, `Retry the confirmed attempt ${confirmation} using the original saved file.`);
          button(body, 'confirm-retry', `Confirm Retry of attempt ${confirmation}`, () => {
            if (!working && confirmation === current.attemptId) {
              void submitAdmission({ binding, operationId: makeId(),
                intent: { action: 'retry', expectedPredecessor: confirmation } });
            }
          }, false, current.attemptId);
          button(body, 'cancel-retry', 'Cancel Retry', () => {
            confirmation = null;
            render('retry', current.attemptId);
          }, false, current.attemptId);
        } else {
          button(body, 'retry', 'Retry inspection', () => {
            if (working) return;
            confirmation = current.attemptId;
            render('confirm-retry', current.attemptId);
          }, false, current.attemptId);
        }
      }
      renderEvidence(current, openPageText);
      renderFindings(current);
      body.append(reviewAction);
      if (!pendingDecision && !admissionHeld && currentVisualEvidence()
        && current.decision?.request.disposition.kind !== 'reviewed') {
        const position = displayedPosition();
        if (position && (!concernDraft || same(concernDraft.position, position))) {
          button(body, 'incomplete', 'Keep review incomplete', () => {
            concernNotice = '';
            concernDraft ??= { position, open: false, unfinished: false, reason: '', recovery: '' };
            concernDraft.open = !concernDraft.open;
            render();
            if (concernDraft.open) focusControl('concern-reason', position);
          }, false, position);
          if (concernDraft?.open) renderConcern(concernDraft, updateConcernControls);
        }
      }
    }
    body.append(draftActions);
    updateConcernControls();
    if (attempt) button(body, 'editor', 'Return to editor', () => void returnToEditor());
    if (decisionMessage) paragraph(body, decisionMessage);
    if (pendingDecision) {
      paragraph(body, `Check decision ${pendingDecision.operationId} for attempt ${pendingDecision.evidence.attemptId}.`);
      button(body, 'check-decision', 'Check review decision', () => void checkDecision());
    }
  }

  function identity(value: AttemptReadback) {
    const { request } = value;
    const predecessor = request.intent.action === 'retry'
      ? ` Retry predecessor ${request.intent.expectedPredecessor}.` : '';
    const configuration = value.configurationCurrent ? '' : ` ${reasons.configuration_unavailable}`;
    return `Operation ${request.operationId}. Attempt ${value.attemptId}.${predecessor} ${stageNames[value.stage]}.${configuration}`;
  }

  function pageProblemMessages() {
    const messages: string[] = [];
    for (const [ordinal, problem] of pageProblems) {
      let reason: string;
      if (problem.kind === 'geometry') {
        reason = `image dimensions are ${problem.width} × ${problem.height}. Expected ${problem.expectedWidth} × ${problem.expectedHeight}`;
      } else if (problem.kind === 'timeout') {
        reason = 'image did not finish loading';
      } else if (problem.kind === 'read-timeout') {
        reason = 'evidence read did not return';
      } else {
        reason = problem.kind === 'display' ? 'image could not be displayed' : `${problem.kind} is unavailable`;
      }
      messages.push(`Page ${ordinal} ${reason}. Check the inspection to recover.`);
    }
    return messages;
  }

  function pageStatus(set: PageSet) {
    const page = displayedPage;
    const current = page ? `Page ${page.key.ordinal} of ${set.pages.length}. ${page.image
      ? 'Page image shown.' : readingPage ? 'Ordered text is shown.' : 'The page image is unavailable. Ordered text is shown.'}` : '';
    const progress = checkingRemainingPages ? coverageMessage(set) : '';
    return [current, progress, ...pageProblemMessages(), verifiedPages.size !== set.pages.length
      ? 'Layout review incomplete.' : '', pageMessage, positionMessage]
      .filter(Boolean).join(' ');
  }

  function coverageMessage(set: PageSet) {
    return `Checking page evidence. ${verifiedPages.size} of ${set.pages.length} pages verified.`;
  }

  function updateCoverageProgress(set: PageSet) {
    if (!coverageProgress) return;
    coverageProgress.setAttribute('aria-valuenow', String(verifiedPages.size));
    coverageProgress.textContent = coverageMessage(set);
  }

  function renderEvidence(current: AttemptReadback, openPageText: Map<string | undefined, unknown>) {
    if (current.textEvidence?.matches) paragraph(body, current.textEvidenceCurrent
      ? 'Extracted text matches this saved version'
      : 'Historical text comparison. The retained text evidence is unavailable.');
    if (current.pages && !current.pages.coverageComplete) paragraph(body, 'Approved name, contact or essential sections are unverified.');
    if (current.textEvidence && !current.textEvidence.matches) {
      paragraph(body, 'The ordered content comparison remains unresolved.');
    }
    const visualEvidenceCurrent = currentVisualEvidence();
    if (visualEvidenceCurrent) {
      paragraph(body, 'Pages ready for review');
    }
    const reviewed = current.decision?.request.disposition.kind === 'reviewed';
    if (!reviewed || !visualEvidenceCurrent) {
      paragraph(body, 'Layout review incomplete');
    }
    if (current.pages) {
      for (const message of pageProblemMessages()) paragraph(body, message);
      if (pageMessage) paragraph(body, pageMessage);
      if (positionMessage) paragraph(body, positionMessage);
    }
    if (current.decision) {
      const decision = current.decision;
      const historical = !visualEvidenceCurrent;
      const result = reviewed
        ? `${decision.reviewer.name} reviewed all ${decision.pageCount} actual pages of version ${decision.request.binding.fileVersionId}.`
        : `${decision.reviewer.name} kept review incomplete for version ${decision.request.binding.fileVersionId}.`;
      paragraph(body, `${historical ? 'Historical decision. ' : ''}${result} ${decision.reviewer.time}`);
    }
    renderPages(current, openPageText);
  }

  function renderPages(current: AttemptReadback, openPageText: Map<string | undefined, unknown>) {
    const set = current.pages;
    if (!set) {
      pagePresentation = null;
      retainedText = doc.createElement('div');
      renderRetainedText();
      body.append(retainedText);
      return;
    }
    const section = doc.createElement('section');
    section.setAttribute('aria-label', 'Saved CV pages');
    body.append(section);
    if (checkingRemainingPages) {
      coverageProgress = paragraph(section, '');
      coverageProgress.setAttribute('role', 'progressbar');
      coverageProgress.setAttribute('aria-label', 'Checking page evidence');
      coverageProgress.setAttribute('aria-valuemin', '0');
      coverageProgress.setAttribute('aria-valuemax', String(set.pages.length));
      updateCoverageProgress(set);
    }
    const ordinal = displayedPage?.key.ordinal ?? 0;
    const navigationOrdinal = displayedPage?.key.ordinal ?? (readingPage ? resumePage(set, current.position)?.key.ordinal : 0);
    if (ordinal) paragraph(section, `Page ${ordinal} of ${set.pages.length}`).dataset.pageCounter = '';
    const page = displayedPage;
    if (pagePresentation?.page !== page) {
      pagePresentation = null;
      if (page) {
        const text = doc.createElement('pre');
        text.textContent = page.text;
        pagePresentation = { page, viewport: doc.createElement('div'), text };
      }
    }
    const viewport = pagePresentation?.viewport ?? doc.createElement('div');
    viewport.setAttribute('role', 'region');
    viewport.setAttribute('aria-label', 'Page image');
    viewport.style.overflow = 'auto';
    viewport.style.maxHeight = '70vh';
    const image = page?.image;
    if (page && image) {
      image.alt = `Saved CV page ${ordinal} of ${set.pages.length}`;
      image.width = page.width;
      image.height = page.height;
      image.style.width = `${zoom}%`;
      image.style.height = 'auto';
      image.style.maxHeight = zoom === 100 ? '65vh' : '';
      image.style.objectFit = zoom === 100 ? 'contain' : '';
      if (image.parentNode !== viewport) viewport.replaceChildren(image);
    } else if (displayedPage) {
      viewport.replaceChildren();
      paragraph(viewport, readingPage ? 'Checking the page image. Ordered text is shown.'
        : 'The page image is unavailable. Ordered text is shown.');
    }
    button(section, 'previous', 'Previous page', () => void selectPage(ordinal - 1, -1),
      !navigationOrdinal || navigationOrdinal <= 1);
    button(section, 'next', 'Next page', () => void selectPage(ordinal + 1, 1),
      !navigationOrdinal || navigationOrdinal >= set.pages.length);
    button(section, 'fit', 'Fit whole page', () => {
      zoom = 100;
      viewport.scrollLeft = 0;
      viewport.scrollTop = 0;
      render();
    }, !image);
    button(section, 'zoom-in', 'Zoom in', () => { zoom = Math.min(300, zoom + 25); render(); }, !image);
    button(section, 'zoom-out', 'Zoom out', () => { zoom = Math.max(100, zoom - 25); render(); }, !image);
    for (const [direction, horizontal, vertical] of [
      ['left', -100, 0], ['right', 100, 0], ['up', 0, -100], ['down', 0, 100],
    ] as const) {
      button(section, `pan-${direction}`, `Pan ${direction}`, () => {
        viewport.scrollLeft += horizontal;
        viewport.scrollTop += vertical;
      }, !image);
    }
    section.append(viewport);
    if (pagePresentation) {
      const label = doc.createElement('h2');
      label.textContent = 'Ordered page text';
      section.append(label, pagePresentation.text);
    }
    for (const [unavailable, problem] of pageProblems) {
      if (unavailable === ordinal || !('text' in problem)) continue;
      const details = doc.createElement('details');
      const label = doc.createElement('summary');
      const id = `unavailable-page-text-${unavailable}`;
      const position = { page: set.pages[unavailable - 1].key, evidence: set.key };
      label.dataset.inspectionControl = id;
      controlEvidence.set(label, position);
      details.open = same(openPageText.get(id), position);
      label.textContent = `Ordered text for unavailable page ${unavailable}`;
      const text = doc.createElement('pre');
      text.textContent = problem.text;
      details.append(label, text);
      section.append(details);
    }
  }

  function renderFindings(current: AttemptReadback) {
    const section = doc.createElement('section');
    const title = doc.createElement('h2');
    title.id = `${scope}-findings`;
    title.textContent = 'Findings and checks';
    section.setAttribute('aria-labelledby', title.id);
    section.append(title);
    body.append(section);
    const list = doc.createElement('ul');
    list.setAttribute('aria-labelledby', title.id);
    section.append(list);
    for (const finding of current.findings) {
      const item = doc.createElement('li');
      const name = doc.createElement('h3');
      name.textContent = `${finding.checkName} · ${states[finding.state]}`;
      item.append(name);
      paragraph(item, finding.reason);
      const location = finding.location;
      if (location.kind === 'page' && current.evidenceCurrent
        && current.pages?.pages.some(page => same(page.key, location.page))) {
        paragraph(item, `Page ${location.page.ordinal}`);
        const control = button(item, `finding-${finding.id}`, `Open page ${location.page.ordinal} for ${finding.checkName}`,
          () => void selectPage(location.page.ordinal, 0, finding), false,
          { action: 'open-page', evidence: current.pages.key, finding });
        control.dataset.opensPage = 'true';
      } else {
        const locationLabel = location.kind === 'section' ? `Section ${location.section}` : 'Location unverified';
        paragraph(item, locationLabel);
        if (finding.expectedPassages.length) button(item, `finding-${finding.id}`,
          `Show expected passages for ${finding.checkName}`, () => {
            selectedFinding = finding;
            render();
            announce(`${finding.checkName}. ${locationLabel}. Expected passages shown.`);
          }, false, { action: 'show-passages', attemptId: current.attemptId, finding });
      }
      paragraph(item, finding.recovery);
      list.append(item);
    }
    const page = displayedPage;
    if (page && current.pages) {
      const evidence = current.pages.key;
      const visualEvidenceCurrent = displayedVisualEvidence();
      for (const kind of requiredChecks(page.key.ordinal, current.pages.pages.length)) {
        const check = current.checks.find(item => same(item.page, page.key) && item.kind === kind);
        const item = doc.createElement('li');
        const name = doc.createElement('h3');
        const state = check && !visualEvidenceCurrent
          ? `Historical (previously ${states[check.state].toLowerCase()})`
          : states[check?.state ?? 'unverified'];
        name.textContent = `${pageCheckNames[kind]} · ${state}`;
        item.append(name);
        paragraph(item, `Page ${page.key.ordinal}`);
        if (!visualEvidenceCurrent) {
          paragraph(item, check ? 'Historical checks. Check the saved evidence to recover current progress.'
            : 'Check the saved evidence before confirming this page check.');
        } else if (check?.state === 'completed') {
          paragraph(item, 'Confirmed for this page evidence.');
        } else {
          paragraph(item, 'Inspect this check on the whole page and at readable zoom.');
        }
        if (visualEvidenceCurrent && current.decision?.request.disposition.kind !== 'reviewed'
          && check?.state !== 'completed') {
          button(item, `credit-${kind}`, `Confirm ${pageCheckNames[kind]} on page ${page.key.ordinal}`,
            () => void credit({ page: page.key, kind, state: 'completed' }, evidence), false,
            { page: page.key, evidence });
        }
        list.append(item);
      }
    }
    if (selectedFinding) {
      const label = doc.createElement('h3');
      label.textContent = 'Full expected passages from the retained review';
      section.append(label);
      for (const passage of selectedFinding.expectedPassages) {
        const text = doc.createElement('pre');
        text.textContent = passage;
        section.append(text);
      }
    }
  }

  function renderConcernControls(reviewAction: HTMLElement, draftActions: HTMLElement) {
    reviewAction.replaceChildren();
    if (canReview()) button(reviewAction, 'reviewed', 'Mark this version reviewed',
      () => void submitDecision({ kind: 'reviewed' }), false, attempt?.pages?.key);
    draftActions.replaceChildren();
    const message = concernDraftMessage();
    if (message) paragraph(draftActions, message);
    const draft = concernDraft;
    if (!draft?.unfinished) return;
    if (reviewedDraftDecision() || !currentVisualEvidence()) {
      const retained = doc.createElement('section');
      retained.setAttribute('aria-label', `Unsubmitted concern draft for page ${draft.position.page.ordinal}`);
      for (const [label, value] of [['Concern or unresolved reason', draft.reason], ['Recovery action', draft.recovery]]) {
        const text = paragraph(retained, value);
        text.style.whiteSpace = 'pre-wrap';
        const title = doc.createElement('h3');
        title.textContent = label;
        text.before(title);
      }
      draftActions.append(retained);
    }
    if (draft.submitted) return;
    button(draftActions, 'withdraw-concern', `Withdraw concern draft for page ${draft.position.page.ordinal}`, control => {
      if (!control.isConnected || concernDraft !== draft || draft.submitted) return;
      concernDraft = null;
      concernNotice = `You withdrew the concern draft for page ${draft.position.page.ordinal}.`;
      render('reviewed', attempt?.pages?.key);
      announceInspection('');
    }, false, draft.position);
  }

  function renderConcern(draft: ConcernDraft, updateConcernControls: () => void) {
    const form = doc.createElement('form');
    const inputs = [
      ['reason', 'Concern or unresolved reason'],
      ['recovery', 'Recovery action'],
    ] as const;
    for (const [kind, label] of inputs) {
      const field = doc.createElement('textarea');
      field.dataset.inspectionControl = `concern-${kind}`;
      controlEvidence.set(field, draft.position);
      field.required = true;
      field.maxLength = 1000;
      field.value = draft[kind];
      field.oninput = () => {
        if (!form.isConnected) return;
        draft[kind] = field.value;
        if (!draft.unfinished && field.value) {
          draft.unfinished = true;
          updateConcernControls();
          announceInspection('');
        }
      };
      const name = doc.createElement('label');
      name.textContent = label;
      name.append(field);
      form.append(name);
    }
    const save = button(form, 'save-incomplete', 'Record incomplete review', () => {}, false, draft.position);
    save.type = 'submit';
    form.onsubmit = event => {
      event.preventDefault();
      if (!form.isConnected || working || readingPage || concernDraft !== draft
        || !same(draft.position, displayedPosition()) || !same(draft.position.evidence, attempt?.pages?.key)) return;
      const reason = draft.reason.trim();
      const recovery = draft.recovery.trim();
      if (!reason || !recovery) return;
      const finding: Finding = {
        id: makeId(), checkName: 'Review concern', state: 'problem', reason, recovery, expectedPassages: [],
        location: { kind: 'page', page: draft.position.page },
      };
      void submitDecision({ kind: 'incomplete', finding }, draft);
    };
    body.append(form);
  }

  function acceptable(value: AttemptReadback) {
    if (!value?.request || !same(binding, value.request.binding)
      || !validId(value.attemptId) || !validId(value.request.operationId) || !Object.hasOwn(stageNames, value.stage)
      || !validDigest(value.requestedConfiguration) || typeof value.configurationCurrent !== 'boolean'
      || !Number.isInteger(value.positionRevision) || value.positionRevision < 0
      || value.positionRevision > maxPositionRevision || (value.positionRevision > 0 && !value.position)
      || (value.positionVisitId !== undefined && (!validId(value.positionVisitId) || !value.positionRevision))
      || (value.reservationDigest !== null && !validDigest(value.reservationDigest))) return false;
    const intent = value.request.intent;
    if (!same(intent, { action: 'start' }) && (intent?.action !== 'retry'
      || !validId(intent.expectedPredecessor) || intent.expectedPredecessor === value.attemptId)) return false;
    if (value.textEvidence && (value.textEvidence.attemptId !== value.attemptId
      || value.textEvidence.inputDigest !== binding.contentDigest)) return false;
    if (value.pages && (value.pages.key.attemptId !== value.attemptId
      || value.pages.key.outputDigest !== value.textEvidence?.outputDigest
      || value.pages.key.comparisonDigest !== value.textEvidence.comparisonDigest
      || value.pages.textMatches !== value.textEvidence.matches
      || value.pages.render.configurationDigest !== value.requestedConfiguration
      || !value.pages.pages.length || value.pages.pages.length > 128
      || value.pages.pages.some((page, index) => page.key.ordinal !== index + 1 || page.width <= 0 || page.height <= 0))) return false;
    if (value.decision && (!value.pages || !validDecision(value.decision, value.pages)
      || !validDecisionRequest(value.decision.request, value.pages, binding))) return false;
    if (value.decisionRecovery === undefined || value.pendingDecision === undefined) return false;
    const recovery = value.decisionRecovery;
    if (recovery !== null && (value.pendingDecision !== null || !value.pages || (recovery.outcome === 'committed'
      ? !same(recovery.decision, value.decision)
      : recovery.outcome !== 'refused' || !terminalDecisionRefusals.has(recovery.reason)))) return false;
    const request = value.pendingDecision ?? (recovery === null ? null : decisionRequest(recovery));
    return (request === null && recovery === null) || (!!request && !!value.pages
      && validDecisionRequest(request, value.pages, binding) && request.settlementRevision <= value.settlementRevision);
  }

  function hold(reason: UnresolvedReason) {
    if (reservationState !== 'fenced') reservationState = 'held';
    attempt = null;
    displayedPage = null;
    confirmedPosition = null;
    lastReservedPosition = null;
    positionIntent = null;
    displayedText = null;
    admissionHeld = true;
    uninspected = false;
    confirmation = null;
    cancelPageReads();
    readingPage = false;
    const alreadyReported = reason === (continuationRefusal ?? refusedAdmission?.reason);
    const original = retainedReservation ? `${reservationIdentity(retainedReservation)}. Local admission is unconfirmed.` : '';
    admissionMessage = [original, alreadyReported ? '' : reasons[reason]].filter(Boolean).join(' ');
    render();
    announceInspection([admissionMessage, 'Check this saved version.'].filter(Boolean).join(' '));
  }

  function recoverDecision(value: AttemptReadback) {
    const recovery = value.decisionRecovery;
    const request = value.pendingDecision ?? (recovery && !same(checkedSettlement, recovery)
      ? decisionRequest(recovery) : null);
    if (!request || (pendingDecision && !same(pendingDecision, request))) return;
    pendingDecision = request;
    decisionPages = value.pages;
    observedSettlement ??= recovery;
  }

  async function apply(value: AttemptReadback, message: string, winner = false) {
    const sameEvidence = samePositionScope(attempt, value);
    const previous = sameEvidence ? displayedPage : null;
    const baseline = sameEvidence ? confirmedPosition : null;
    const durable = baseline && value.positionRevision < baseline.positionRevision ? baseline
      : { position: value.position, positionRevision: value.positionRevision };
    const intent = positionIntent;
    const keepIntent = !!(previous && intent && intent.operationId === value.request.operationId
      && same(intent.position.evidence, value.pages?.key) && same(intent.position.page, previous.key)
      && (intent.revision === null ? precedesNavigation(value)
        : durable.positionRevision < intent.revision));
    if (!keepIntent) {
      if (intent) intent.canceled = true;
      positionIntent = null;
      positionMessage = '';
    }
    if (pendingNavigation || (intent && !keepIntent && !same(intent.position, durable.position))) {
      message += sameEvidence ? ' Page navigation was canceled because a newer saved position was confirmed.'
        : ' Page navigation was canceled because the inspection evidence changed.';
    }
    confirmedPosition = value.evidenceCurrent && value.pages ? durable : null;
    if (!sameEvidence) lastReservedPosition = null;
    attempt = value;
    operation = value.request;
    disputedAdmission = null;
    refusedAdmission = null;
    if (retainedReservation && !matchesReservedAttempt(value, retainedReservation)) retainedReservation = null;
    reservationState = retainedReservation ? 'fenced' : 'held';
    continuationRefusal = null;
    showingWinner = winner;
    decisionMessage = '';
    recoverDecision(value);
    uninspected = false;
    admissionHeld = false;
    admissionMessage = message;
    confirmation = null;
    readingPage = !!value.pages;
    displayedPage = previous;
    displayedText = null;
    const signal = beginPageRead();
    pageMessage = '';
    if (!sameEvidence) {
      pageProblems.clear();
      verifiedPages.clear();
    }
    if (concernDraft && (!value.pages || !same(concernDraft.position.evidence, value.pages.key)
      || !containsPage(value.pages, concernDraft.position.page))) {
      if (concernDraft.unfinished) {
        concernNotice = `The concern draft for page ${concernDraft.position.page.ordinal} was withdrawn because the evidence changed.`;
      }
      concernDraft = null;
    }
    if (!sameEvidence) {
      selectedFinding = null;
      zoom = 100;
    }
    // The native request has settled. Page validation can be superseded by an explicit Check.
    setWorking(false);
    render();
    announceInspection(`${message} ${identity(value)}`.trim());
    if (value.pages) await restorePage(value, keepIntent ? intent.position : durable.position, signal);
    else {
      readingPage = false;
      positionProblem = false;
      if (value.textEvidence && value.textEvidenceCurrent) void restoreText(value, value.textEvidence, signal);
    }
  }

  function renderRetainedText() {
    if (!retainedText) return;
    retainedText.replaceChildren();
    if (!displayedText) {
      if (pageMessage) paragraph(retainedText, pageMessage);
      return;
    }
    const label = doc.createElement('h2');
    label.textContent = 'Ordered decoded text';
    const text = doc.createElement('pre');
    text.textContent = displayedText.orderedText;
    retainedText.append(label, text);
  }

  async function restoreText(value: AttemptReadback, evidence: NonNullable<AttemptReadback['textEvidence']>, signal: AbortSignal) {
    const operationAtRead = operationTicket;
    let text: DisplayTextEvidence | null;
    try { text = writer ? await writer.readText(binding, evidence) : null; } catch { text = null; }
    if (signal.aborted || !stillActive(operationAtRead)) return;
    if (text && same(text.evidence, evidence)) displayedText = text;
    else pageMessage = 'Ordered decoded text is unavailable. Check the inspection to recover.';
    renderRetainedText();
    announceInspection(`${admissionMessage} ${identity(value)} ${pageMessage}`.trim());
  }

  function matchesReservationRequest(query: AdmissionCheck, request: AdmissionRequest) {
    if (!request || !validId(request.operationId) || !same(request.binding, binding)
      || !same(request, { operationId: request.operationId, binding, intent: request.intent })) return false;
    const intent = request.intent;
    if (!same(intent, { action: 'start' }) && (intent?.action !== 'retry'
      || !validId(intent.expectedPredecessor)
      || !same(intent, { action: 'retry', expectedPredecessor: intent.expectedPredecessor }))) return false;
    return query.kind === 'saved_binding'
      || (query.kind === 'original_operation' && same(query.request, request))
      || (query.kind === 'original_reservation' && same(query.reservation.request, request));
  }

  function matchesReservation(query: AdmissionCheck, value: AdmissionContinuation) {
    return !!value && matchesReservationRequest(query, value.request)
      && validId(value.attemptId) && validDigest(value.requestedConfiguration) && validDigest(value.reservationDigest)
      && (value.request.intent.action === 'start' || value.attemptId !== value.request.intent.expectedPredecessor)
      && same(value, { request: value.request, attemptId: value.attemptId,
        requestedConfiguration: value.requestedConfiguration, reservationDigest: value.reservationDigest })
      && (query.kind !== 'original_reservation' || same(query.reservation, value));
  }

  function matchesReservedAttempt(value: AttemptReadback, original: AdmissionContinuation) {
    return same(value.request, original.request) && value.attemptId === original.attemptId
      && value.requestedConfiguration === original.requestedConfiguration
      && value.reservationDigest === original.reservationDigest;
  }

  async function check(control?: HTMLElement, current = false) {
    if (working || disposed) return;
    const ownsFocus = control ? captureFocus(control) : () => false;
    const retained = disputedAdmission ?? refusedAdmission?.request;
    if (retained && !same(binding, retained.binding)) {
      hold('binding_unconfirmed');
      return;
    }
    const ticket = ++operationTicket;
    passiveCheckTicket = ticket;
    setWorking(true);
    const disputed = disputedAdmission;
    const exact = current ? null : disputed ?? operation;
    const scoped: AdmissionCheck = { kind: 'saved_binding', binding };
    const refusal = current ? null : refusedAdmission?.request;
    let query: AdmissionCheck = !current && retainedReservation
      ? { kind: 'original_reservation', reservation: structuredClone(retainedReservation) }
      : exact ? { kind: 'original_operation', request: exact }
        : refusal?.intent.action === 'retry' ? { kind: 'admission_winner', request: refusal } : scoped;
    announceInspection('Reading saved inspection…');
    try {
      let result = await service.check(query);
      if (!stillActive(ticket)) return;
      if (disputed && query.kind === 'original_operation'
        && same(result, { outcome: 'operation_absent', request: disputed })) {
        query = { kind: 'admission_winner', request: disputed };
        result = await service.check(query);
        if (!stillActive(ticket)) return;
      }
      const recoveredRetry = query.kind === 'admission_winner' ? query.request : null;
      if (result.outcome === 'unconfirmed' && Object.hasOwn(reasons, result.reason)) {
        hold(result.reason);
      } else if (result.outcome === 'reservation_held' && matchesReservation(query, result.reservation)
        && Object.hasOwn(reasons, result.reason) && typeof result.publicationFenced === 'boolean'
        && same(result, { outcome: 'reservation_held', reservation: result.reservation,
          publicationFenced: result.publicationFenced, reason: result.reason })) {
        retainedReservation = structuredClone(result.reservation);
        disputedAdmission = retainedReservation.request;
        if (result.publicationFenced) reservationState = 'fenced';
        hold(result.reason);
      } else if (same(result, { outcome: 'uninspected' }) && !exact && !current
        && (!refusal || refusal.intent.action === 'start')) {
        refusedAdmission = null;
        admissionHeld = false;
        admissionMessage = '';
        uninspected = true;
        setWorking(false);
        render();
        if (refusal && ownsFocus()) focusControl('start');
        announce('Uninspected. Start inspection is available.');
      } else if ((result.outcome === 'start_reserved' || result.outcome === 'retry_reserved')
        && reservationState !== 'fenced' && matchesReservation(query, result.continuation)
        && result.outcome === `${result.continuation.request.intent.action}_reserved`
        && same(result, { outcome: result.outcome, continuation: result.continuation })) {
        const { request } = result.continuation;
        const action = request.intent.action === 'start' ? 'Start' : 'Retry';
        retainedReservation = structuredClone(result.continuation);
        disputedAdmission = retainedReservation.request;
        reservationState = 'continuable';
        refusedAdmission = null;
        admissionHeld = true;
        uninspected = false;
        confirmation = null;
        continuationRefusal = null;
        admissionMessage = `${reservationIdentity(retainedReservation)} was reserved before admission. Continue the original ${action} when ready.`;
        setWorking(false);
        render();
        if (ownsFocus()) focusControl(`continue-${request.intent.action}`, retainedReservation);
        announceInspection(admissionMessage);
      } else if (recoveredRetry?.intent.action === 'retry' && result.outcome === 'retry_predecessor_eligible'
        && same(result, { outcome: 'retry_predecessor_eligible', request: recoveredRetry, attempt: result.attempt })
        && acceptable(result.attempt) && result.attempt.attemptId === recoveredRetry.intent.expectedPredecessor
        && result.attempt.request.operationId !== recoveredRetry.operationId && result.attempt.retryEligible
        && result.attempt.status.kind === 'ended' && result.attempt.status.cleanup !== 'unknown') {
        setWorking(false);
        const applying = apply(result.attempt, 'The confirmed predecessor is still eligible. Retry inspection is available.');
        if (ownsFocus()) focusControl('retry', result.attempt.attemptId);
        await applying;
      } else if (result.outcome === 'confirmed' && acceptable(result.attempt)
        && (query.kind === 'original_reservation' ? matchesReservedAttempt(result.attempt, query.reservation)
          : query.kind === 'original_operation' ? same(query.request, result.attempt.request)
          : query.kind === 'admission_winner' ? controlsSubmittedBinding(result.attempt, query.request)
            && (query.request.intent.action === 'retry' || result.attempt.request.intent.action === 'start')
            : !refusal || controlsSubmittedBinding(result.attempt, refusal))) {
        const winner = query.kind === 'admission_winner';
        const recovered = query.kind === 'admission_winner' ? query.request : refusal;
        const superseded = recovered?.intent.action === 'retry' && result.attempt.attemptId !== recovered.intent.expectedPredecessor;
        let message = superseded ? 'The confirmed Retry predecessor was superseded. The winning Retry is shown.'
          : recovered ? 'The original inspection is shown.' : 'Inspection confirmed.';
        const navigation = pendingNavigation;
        if (navigation && samePositionScope(attempt, result.attempt) && precedesNavigation(result.attempt)) {
          // A same-evidence Check can observe the old page while a deliberate read is still qualifying.
          // Let that bounded read register its visit before reconciling the passive snapshot.
          announceInspection(`${message} ${identity(result.attempt)} Reading the selected page…`);
          await navigation;
          if (!stillActive(ticket)) return;
        }
        const checked = result.attempt;
        const uncertain = uncertainPosition;
        if (uncertain && query.kind === 'original_operation' && same(uncertain.request, query.request)
          && checked.evidenceCurrent && same(checked.pages?.key, uncertain.position.evidence)) {
          uncertainPosition = null;
          const originalPublished = checked.positionRevision === uncertain.order.revision
            && checked.positionVisitId === uncertain.order.visitId && same(checked.position, uncertain.position);
          if (!originalPublished && checked.positionRevision <= uncertain.order.revision) {
            message += ' The original page position Save remains unconfirmed.';
          }
        }
        passiveCheckTicket = null;
        await apply(result.attempt, message, winner || (!current && showingWinner));
      } else {
        hold(query.kind === 'admission_winner' && query.request.intent.action === 'retry'
          ? 'predecessor_unconfirmed' : 'operation_unobserved');
      }
    } catch {
      if (stillActive(ticket)) hold('inspection_state_unreadable');
    } finally {
      if (passiveCheckTicket === ticket) passiveCheckTicket = null;
      if (stillActive(ticket)) setWorking(false);
    }
  }

  function controlsSubmittedBinding(value: AttemptReadback, submitted: AdmissionRequest) {
    if (value.request.operationId === submitted.operationId) return false;
    if (submitted.intent.action === 'start') return true;
    const target = submitted.intent.expectedPredecessor;
    return (value.request.intent.action === 'retry' && value.request.intent.expectedPredecessor === target)
      || (value.attemptId === target && !value.retryEligible
        && (value.status.kind !== 'ended' || value.status.cleanup === 'unknown'));
  }

  // Both actions use the same readback handling. Native code guards each action against
  // changes to the controlling attempt in another view.
  async function submitAdmission(request: AdmissionRequest, continuation?: AdmissionContinuation) {
    if (!writer || disposed || working || pendingDecision || !same(binding, request.binding)
      || (continuation ? reservationState !== 'continuable' || !same(retainedReservation, continuation) : admissionHeld)) return;
    if (!continuation) {
      retainedReservation = null;
      reservationState = 'held';
    }
    const submitted = structuredClone(request);
    const ticket = ++operationTicket;
    setWorking(true);
    continuationRefusal = null;
    announce(submitted.intent.action === 'retry' ? 'Requesting Retry…' : 'Requesting inspection…');
    try {
      const result = continuation
        ? await writer.continueAdmission(structuredClone(continuation))
        : await writer.admit(submitted);
      if (!stillActive(ticket)) return;
      if (result.outcome === 'refused' && same(result, { outcome: 'refused', reason: result.reason })
        && Object.hasOwn(reasons, result.reason)) {
        if (continuation) {
          continuationRefusal = result.reason;
        } else {
          operation = null;
          refusedAdmission = { request: submitted, reason: result.reason };
        }
        hold(result.reason);
        return;
      }
      if (result.outcome === 'unconfirmed' && same(result, { outcome: 'unconfirmed', request: submitted, reason: result.reason })
        && Object.hasOwn(reasons, result.reason)) {
        disputedAdmission = submitted;
        hold(result.reason);
        return;
      }
      if (result.outcome !== 'admitted' && result.outcome !== 'replay'
        && result.outcome !== 'existing' && result.outcome !== 'superseded') {
        disputedAdmission = submitted;
        hold('operation_unobserved');
        return;
      }
      const returned = result.attempt;
      const target = submitted.intent.action === 'retry' ? submitted.intent.expectedPredecessor : null;
      const attributed = returned.request.intent.action === 'retry'
        && returned.request.intent.expectedPredecessor === target;
      const correlated = result.outcome === 'admitted' || result.outcome === 'replay'
        ? same(returned.request, submitted)
          && (!continuation || matchesReservedAttempt(returned, continuation))
        : !continuation && returned.request.operationId !== submitted.operationId && (result.outcome === 'superseded'
          ? attributed : !target || returned.attemptId === target || attributed);
      if (!correlated || !acceptable(returned)) {
        disputedAdmission = submitted;
        hold('operation_unobserved');
      } else {
        await apply(returned, result.outcome === 'superseded'
          ? 'The confirmed Retry predecessor was superseded. The winning Retry is shown.'
          : result.outcome === 'existing' || result.outcome === 'replay' ? 'The original inspection is shown.' : 'Inspection confirmed.',
          attributed && (result.outcome === 'existing' || result.outcome === 'superseded'));
      }
    } catch {
      if (stillActive(ticket)) {
        disputedAdmission = submitted;
        hold('operation_unobserved');
      }
    } finally {
      if (stillActive(ticket)) setWorking(false);
    }
  }

  function loadPageImage(source: string, page: PageEvidence, signal: AbortSignal, deadline: number): Promise<PageImageResult | null> {
    if (signal.aborted) return Promise.resolve(null);
    const remaining = deadline - performance.now();
    if (remaining <= 0) return Promise.resolve({ kind: 'timeout' });
    return new Promise(resolve => {
      const image = doc.createElement('img');
      const cancel = () => settle(null);
      const settle = (result: PageImageResult | null) => {
        clearTimeout(timeout);
        signal.removeEventListener('abort', cancel);
        image.onload = null;
        image.onerror = null;
        if (result?.kind !== 'loaded') image.removeAttribute('src');
        resolve(result);
      };
      const timeout = setTimeout(() => settle({ kind: 'timeout' }), Math.ceil(remaining));
      const finish = (result: PageImageResult) => settle(performance.now() >= deadline ? { kind: 'timeout' } : result);
      signal.addEventListener('abort', cancel, { once: true });
      image.onload = () => {
        const { naturalWidth: width, naturalHeight: height } = image;
        finish(width === page.width && height === page.height
          ? { kind: 'loaded', image }
          : { kind: 'geometry', width, height, expectedWidth: page.width, expectedHeight: page.height });
      };
      image.onerror = () => finish({ kind: 'display' });
      image.src = source;
    });
  }

  function readPageEvidence(position: ResumePosition, signal: AbortSignal, deadline: number, directional: boolean):
    Promise<DisplayPage | null | 'read-timeout'> {
    if (signal.aborted) return Promise.resolve(null);
    const remaining = deadline - performance.now();
    if (remaining <= 0) return Promise.resolve('read-timeout');
    return new Promise(resolve => {
      let settled = false;
      const cancel = () => settle(null);
      const settle = (result: DisplayPage | null | 'read-timeout') => {
        if (settled) return;
        settled = true;
        clearTimeout(timeout);
        signal.removeEventListener('abort', cancel);
        resolve(result);
      };
      const timeout = setTimeout(() => settle('read-timeout'), Math.ceil(remaining));
      const finish = (result: DisplayPage | null) => settle(performance.now() >= deadline ? 'read-timeout' : result);
      signal.addEventListener('abort', cancel, { once: true });
      const ordinal = position.page.ordinal;
      // Releasing a speculative image wait does not cancel its native reply.
      const pending = directional ? directionalPageReads.get(ordinal) : undefined;
      const read = pending ?? Promise.resolve().then(() => signal.aborted ? null
        : readOnly ? service.readPage(structuredClone(binding), structuredClone(position))
          : service.readPage(binding, position)).catch(() => null);
      if (directional && !pending) {
        directionalPageReads.set(ordinal, read);
        void read.then(() => {
          if (directionalPageReads.get(ordinal) === read) directionalPageReads.delete(ordinal);
        });
      }
      void read.then(finish);
    });
  }

  function applyQualification(set: PageSet, ordinal: number, result: PageQualification) {
    if (result.problem) {
      verifiedPages.delete(ordinal);
      pageProblems.set(ordinal, result.problem);
    } else {
      verifiedPages.add(ordinal);
      pageProblems.delete(ordinal);
    }
    updateCoverageProgress(set);
  }

  function qualifyPage(set: PageSet, page: PageEvidence, signal: AbortSignal, deadline: number, showTextWhileLoading = false) {
    const ordinal = page.key.ordinal;
    verifiedPages.delete(ordinal);
    updateCoverageProgress(set);
    const reading = readPage(set, page, signal, deadline, showTextWhileLoading).then(result => {
      if (!signal.aborted && result) applyQualification(set, ordinal, result);
      return result;
    }).finally(() => {
      if (pendingPageReads.get(ordinal) === reading) pendingPageReads.delete(ordinal);
    });
    pendingPageReads.set(ordinal, reading);
    return reading;
  }

  async function readPage(set: PageSet, item: PageEvidence, signal: AbortSignal, deadline: number,
    showTextWhileLoading = false, directional = false): Promise<PageQualification | null> {
    const position = { page: item.key, evidence: set.key };
    const ordinal = item.key.ordinal;
    const operationAtRead = operationTicket;
    const reply = await readPageEvidence(position, signal, deadline, directional);
    if (signal.aborted) return null;
    if (reply === 'read-timeout') return { display: null, problem: { kind: 'read-timeout' } };
    if (!verifiedDisplay(reply, item, position)) return { display: null, problem: { kind: 'evidence' } };
    const { imageData, ...display } = reply;
    if (imageData && showTextWhileLoading && !displayedPage) {
      displayedPage = { ...display, image: null };
      render();
    }
    if (imageData && showTextWhileLoading && stillActive(operationAtRead)) {
      announceInspection(`${pageStatus(set)} Checking the image on page ${ordinal}.`.trim());
    }
    const result = imageData ? await loadPageImage(imageData, item, signal, deadline) : { kind: 'image' } as const;
    if (signal.aborted || !result) return null;
    if (result.kind === 'loaded') return { display: { ...display, image: result.image }, problem: null };
    return { display: { ...display, image: null }, problem: { ...result, text: display.text } };
  }

  async function restorePage(value: AttemptReadback, position: ResumePosition | null, signal: AbortSignal) {
    const set = value.pages!;
    const operationAtRead = operationTicket;
    const selectionAtRead = pageSelection;
    positionProblem = !value.evidenceCurrent;
    const desired = resumePage(set, position);
    const report = () => {
      if (stillActive(operationAtRead)) {
        announceInspection(`${admissionMessage} ${identity(value)} ${pageStatus(set)}`.trim());
      }
    };
    const deadline = performance.now() + pageEvidenceTimeout;
    if (desired) announceInspection(`${identity(value)} Reading evidence for page ${desired.key.ordinal}…`);
    const preferred = desired && qualifyPage(set, desired, signal, deadline, true);
    // Keep resume precedence while validating all unresolved pages within the same deadline.
    const remaining = set.pages.filter(page => page !== desired && !verifiedPages.has(page.key.ordinal));
    const previouslyVerified = set.pages.filter(page => page !== desired && verifiedPages.has(page.key.ordinal));
    const reads = remaining.map(page => qualifyPage(set, page, signal, deadline));
    const prepareFallback = () => {
      if (signal.aborted) return;
      reads.push(...previouslyVerified.splice(0).map(page => qualifyPage(set, page, signal, deadline)));
      checkingRemainingPages = reads.length > 0;
    };
    checkingRemainingPages = reads.length > 0;
    // Revalidate possible fallbacks as well if a previously verified resume page is slow.
    const timer = previouslyVerified.length ? setTimeout(prepareFallback, 0) : undefined;
    const restored = (await preferred)?.display ?? null;
    clearTimeout(timer);
    if (signal.aborted) return;
    if (!restored?.image) prepareFallback();
    const previous = displayedPage;
    if (!previous?.image || !restored?.image || !value.evidenceCurrent
      || !same(previous.key, restored.key) || !same(previous.evidence, restored.evidence)
      || previous.width !== restored.width || previous.height !== restored.height || previous.text !== restored.text
      || previous.image.getAttribute('src') !== restored.image.getAttribute('src')) {
      displayedPage = restored;
      zoom = 100;
      selectedFinding = null;
    }
    positionProblem ||= !restored?.image;
    readingPage = false;
    pageMessage = !value.evidenceCurrent || !restored?.image
      ? 'Saved page evidence is unavailable or mismatched. Verified pages are shown when available. Check the inspection to recover.'
      : '';
    render();
    report();
    if (!checkingRemainingPages) return;

    await Promise.all(reads.map(async reading => {
      const fallback = (await reading)?.display;
      if (!signal.aborted && fallback && pageSelection === selectionAtRead
        && !displayedPage?.image && (fallback.image || !displayedPage)) {
        displayedPage = fallback;
        render();
        report();
      }
    }));
    if (signal.aborted) return;
    checkingRemainingPages = false;
    render();
    if (!readingPage) report();
  }

  async function readInDirection(set: PageSet, ordinal: number, step: -1 | 0 | 1, signal: AbortSignal) {
    const deadline = performance.now() + pageEvidenceTimeout;
    const speculative = new AbortController();
    const cancel = () => speculative.abort();
    signal.addEventListener('abort', cancel, { once: true });
    const read = (target: number) => pendingPageReads.get(target)
      ?? readPage(set, set.pages[target - 1], speculative.signal, deadline, false, true);
    const candidates = [read(ordinal)];
    const readAhead = () => {
      if (!step || candidates.length > 1 || speculative.signal.aborted) return;
      for (let target = ordinal + step; target >= 1 && target <= set.pages.length; target += step) {
        candidates.push(read(target));
      }
    };
    // A prompt adjacent result needs no extra work. A slow result must not
    // consume the budget for every other candidate in the direction.
    const timer = step ? setTimeout(readAhead, 0) : undefined;
    let fallback: ReadablePage | null = null;
    try {
      for (let index = 0; index < candidates.length; index++) {
        const result = await candidates[index];
        if (signal.aborted || !result) return null;
        applyQualification(set, ordinal + index * step, result);
        if (result.display?.image || !step) return result.display;
        fallback ??= result.display;
        readAhead();
      }
      return fallback;
    } finally {
      clearTimeout(timer);
      signal.removeEventListener('abort', cancel);
      cancel();
    }
  }

  function unavailablePages() {
    if (disposed || !readOnly) return;
    cancelPageReads();
    attempt = null;
    displayedPage = null;
    readingPage = false;
    render();
    announce('These saved pages could not be verified. Choose Return to saved document to check the file again.');
  }

  async function openSavedPages() {
    if (!readOnly) return;
    const signal = beginPageRead();
    const timeout = setTimeout(unavailablePages, pageEvidenceTimeout);
    const stop = () => clearTimeout(timeout);
    signal.addEventListener('abort', stop, { once: true });
    announce('Checking the saved pages for this Word version…');
    try {
      if (!same(binding, readOnly.request.binding)) return unavailablePages();
      const result = await service.check({ kind: 'original_operation', request: structuredClone(readOnly.request) });
      if (signal.aborted) return;
      if (result.outcome !== 'confirmed') return unavailablePages();
      const saved = structuredClone(result.attempt);
      if (!acceptable(saved) || !same(saved.request, readOnly.request) || saved.stage !== 'pages_ready'
        || saved.status.kind !== 'finished' || saved.configurationCurrent !== true || saved.evidenceCurrent !== true
        || saved.textEvidenceCurrent !== true || !saved.textEvidence || !saved.pages
        || !same(saved.pages.key, readOnly.evidence) || !same(saved.textEvidence, readOnly.textEvidence)) {
        return unavailablePages();
      }
      if (controlled) {
        const { pages, reservationDigest } = controlled;
        const manifest = pages.render.artifactManifestDigest;
        if (!same(saved.request.intent, { action: 'start' }) || !same(saved.status, { kind: 'finished' })
          || !validDigest(reservationDigest) || saved.reservationDigest !== reservationDigest
          || !same(saved.pages, pages) || pages.render.outputFormat !== 'pdf' || !validDigest(manifest)
          || !('artifactManifestDigest' in saved.textEvidence) || saved.textEvidence.artifactManifestDigest !== manifest
          || !validDigest(saved.textEvidence.orderedTextDigest) || !saved.textEvidence.matches
          || !pages.coverageComplete || saved.retryEligible !== false
          || saved.position !== null || saved.positionRevision !== 0
          || !same(saved.checks, []) || !same(saved.findings, [])
          || saved.decision !== null || saved.pendingDecision !== null || saved.decisionRecovery !== null) return unavailablePages();
      } else {
        const text = 'readText' in service && await service.readText(structuredClone(binding), structuredClone(saved.textEvidence));
        if (signal.aborted) return;
        if (!text || typeof text.orderedText !== 'string' || !same(text.evidence, saved.textEvidence)) return unavailablePages();
      }
      attempt = saved;
    } catch { if (!signal.aborted) unavailablePages(); return; }
    finally { stop(); signal.removeEventListener('abort', stop); }
    // Reading a previous export is independent of the reviewer's saved position.
    await showSavedPage(1);
  }

  async function showSavedPage(ordinal: number) {
    const set = attempt?.pages;
    if (!readOnly || !set || readingPage || !set.pages[ordinal - 1]) return;
    const signal = beginPageRead();
    readingPage = true;
    displayedPage = null;
    // Leave the active navigation button in place while retiring the old page.
    if (pagePresentation) {
      // The image and its ordered text follow the page controls.
      const viewport = pagePresentation.viewport;
      while (viewport.nextSibling) viewport.nextSibling.remove();
      viewport.remove();
    }
    pagePresentation = null;
    body.querySelector('[data-page-counter]')?.remove();
    updateControlAvailability();
    announce(`Reading page ${ordinal} of ${set.pages.length}…`);
    try {
      const result = await readPage(set, set.pages[ordinal - 1], signal, performance.now() + pageEvidenceTimeout);
      if (signal.aborted) return;
      if (!result?.display?.image || typeof result.display.text !== 'string') return unavailablePages();
      displayedPage = result.display;
      readingPage = false;
      zoom = 100;
      render(ordinal === set.pages.length ? 'previous' : 'next');
      announce(`Page ${ordinal} of ${set.pages.length}.`);
    } catch { if (!signal.aborted) unavailablePages(); }
  }

  async function selectPage(ordinal: number, step: -1 | 0 | 1, finding: Finding | null = null) {
    const current = attempt;
    const set = current?.pages;
    if (!current || !set || ordinal < 1 || ordinal > set.pages.length || readingPage || working) return;
    if (readOnly) return showSavedPage(ordinal);
    if (uncertainPosition && same(current.request, uncertainPosition.request)
      && same(set.key, uncertainPosition.position.evidence)) {
      announceInspection('Check this inspection to read back the original page position Save.');
      return;
    }
    const operationAtRead = operationTicket;
    const observedRevision = confirmedPosition?.positionRevision ?? current.positionRevision;
    const operationId = current.request.operationId;
    const { attemptId, outputDigest, pageSetDigest, comparisonDigest, coverageDigest } = set.key;
    const scope = JSON.stringify([binding.fileVersionId, operationId, attemptId, outputDigest,
      pageSetDigest, comparisonDigest, coverageDigest]);
    const predecessorId = localVisits.get(doc)?.get(scope)?.visit.id;
    const visit: PositionVisit = { id: crypto.randomUUID() };
    if (predecessorId) visit.predecessorId = predecessorId;
    const sequence = ++visitSequence;
    ++pageSelection;
    const signal = pageReads.signal;
    readingPage = true;
    updateControlAvailability();
    announce(`Reading page ${ordinal}…`);
    const navigation = readInDirection(set, ordinal, step, signal);
    pendingNavigation = navigation;
    const display = await navigation;
    if (signal.aborted) return;
    pendingNavigation = null;
    readingPage = false;
    if (!display) {
      render();
      if (stillActive(operationAtRead)) announceInspection(pageStatus(set));
      return;
    }
    displayedPage = display;
    positionMessage = '';
    if (concernDraft && !concernDraft.unfinished && !same(concernDraft.position, displayedPosition())) concernDraft = null;
    selectedFinding = finding;
    zoom = 100;
    const next = display.key.ordinal === set.pages.length ? 'previous' : 'next';
    render(next);
    if (stillActive(operationAtRead)) {
      announceInspection(`${pageStatus(set)}${finding ? ' The full expected passage is shown.' : ''}`);
    } else if (passiveCheckTicket !== operationTicket) return;
    if (current.evidenceCurrent && display.image) {
      const position = { evidence: set.key, page: display.key };
      const intent: PositionIntent = { position, operationId, observedRevision, visit, sequence, scope,
        revision: null, canceled: false };
      positionIntent = intent;
      // Check can return an older snapshot, or its reply can remain outstanding.
      // Publish the qualified visit through the native order and evidence fences.
      void saveVisit(current, set, intent);
    } else {
      positionIntent = null;
    }
  }

  async function saveVisit(current: AttemptReadback, set: PageSet, intent: PositionIntent) {
    if (!writer) return;
    const canReserve = () => !intent.canceled && samePositionScope(attempt, current);
    if (!canReserve()) return;
    const { position } = intent;
    const reservation = await reservePosition(doc, writer, binding, intent, canReserve);
    if (reservation?.outcome === 'refused' || intent.canceled) forgetLocalVisit(doc, intent);
    let reply: PositionWrite | null = reservation?.outcome === 'refused' || reservation?.outcome === 'unconfirmed'
      ? reservation : null;
    if (reservation?.outcome === 'reserved' && canReserve()) {
      const { order } = reservation;
      intent.revision = order.revision;
      if (order.revision > (lastReservedPosition?.positionRevision ?? 0)) {
        lastReservedPosition = { position, positionRevision: order.revision };
      }
      if (confirmedPosition && order.revision <= confirmedPosition.positionRevision) return;
      try { reply = await writer.savePosition(binding, position, order); } catch { reply = null; }
      if (same(reply, { outcome: 'saved', position, order }) && samePositionScope(attempt, current)) {
        forgetLocalVisit(doc, intent);
        if (!confirmedPosition || order.revision > confirmedPosition.positionRevision) {
          confirmedPosition = { position, positionRevision: order.revision };
        }
        if (positionIntent === intent) positionIntent = null;
        return;
      }
      forgetLocalVisit(doc, intent);
      if (reply?.outcome !== 'refused' && positionIntent === intent && !disposed) {
        uncertainPosition = { request: current.request, position, order };
      }
    }
    if (positionIntent !== intent || disposed) return;
    // Keep a conflicting visit available for Check to reconcile against the saved page.
    if (reply?.outcome === 'refused' && reply.reason !== 'revision_changed') positionIntent = null;
    if (!same(position, displayedPosition())) return;
    const refusal = reply?.outcome === 'refused' && Object.hasOwn(reasons, reply.reason)
      ? reply.reason === 'revision_changed' ? ' A newer or conflicting visit holds the page position order.'
        : ` ${reasons[reply.reason]}` : '';
    positionMessage = `The last viewed page position could not be confirmed.${refusal} Check this inspection to recover.`;
    render();
    if (!working) announceInspection(pageStatus(set));
    else if (passiveCheckTicket === operationTicket) {
      announceInspection(`Reading saved inspection… ${pageStatus(set)}`);
    }
  }

  async function credit(check: PageCheck, evidence: ResumePosition['evidence']) {
    if (!writer || working || disposed || !attempt || !currentVisualEvidence()
      || attempt.decision?.request.disposition.kind === 'reviewed'
      || !same({ page: check.page, evidence }, displayedPosition())) return;
    const current = attempt;
    const ticket = ++operationTicket;
    setWorking(true);
    announceInspection(`Recording ${pageCheckNames[check.kind]} for page ${check.page.ordinal}…`);
    try {
      const result = await writer.recordCheck(binding, evidence, check);
      if (!stillActive(ticket)) return;
      if (result.outcome === 'confirmed' && acceptable(result.attempt)
        && same(current.request, result.attempt.request) && same(current.pages, result.attempt.pages)) {
        attempt = result.attempt;
        recoverDecision(attempt);
        render('next');
        announceInspection(`${pageCheckNames[check.kind]} recorded for page ${check.page.ordinal}.`);
      } else {
        positionProblem = true;
        pageMessage = 'The page check could not be confirmed. Check this inspection to recover.';
        render();
        announce(pageMessage);
      }
    } catch {
      if (stillActive(ticket)) {
        positionProblem = true;
        render();
        announce('The page check could not be confirmed. Check this inspection to recover.');
      }
    } finally {
      if (stillActive(ticket)) setWorking(false);
    }
  }

  async function submitDecision(disposition: DecisionRequest['disposition'], draft?: ConcernDraft) {
    if (!writer || working || disposed || admissionHeld || !attempt?.pages || !currentVisualEvidence() || pendingDecision
      || attempt.decision?.request.disposition.kind === 'reviewed'
      || (disposition.kind === 'reviewed' && !canReview())) return;
    const request: DecisionRequest = {
      operationId: makeId(), binding, disposition, evidence: attempt.pages.key,
      settlementRevision: attempt.settlementRevision,
    };
    if (draft) draft.submitted = request;
    pendingDecision = request;
    decisionPages = attempt.pages;
    observedSettlement = null;
    render('check-decision');
    await readDecision(request, () => writer.decide(request));
  }

  async function checkDecision() {
    const request = pendingDecision;
    if (!writer || !request || disposed || checkingDecision) return;
    checkingDecision = true;
    try {
      await readDecision(request, () => writer.checkDecision(request));
    } finally {
      checkingDecision = false;
      if (!disposed) updateControlAvailability();
    }
  }

  async function readDecision(request: DecisionRequest, read: () => Promise<DecisionReadback>) {
    const ticket = ++operationTicket;
    setWorking(true);
    announce('Checking the review decision…');
    try {
      const result = await read();
      if (!stillActive(ticket)) return;
      const currentPages = !!attempt?.evidenceCurrent && same(request.evidence, attempt.pages?.key);
      const resultMatches = !observedSettlement || same(observedSettlement, result);
      const refused = result?.outcome === 'refused' && terminalDecisionRefusals.has(result.reason)
        && same(result, { outcome: 'refused', request, reason: result.reason });
      const committed = result?.outcome === 'committed' && same(result.decision?.request, request)
        && !!decisionPages && validDecision(result.decision, decisionPages)
        && (!attempt || !currentPages || matchesDecisionProgress(result.decision, attempt));
      if (!resultMatches || (!refused && !committed)) {
        render('check-decision');
        announce('The review decision is unconfirmed. Check the original decision.');
        return;
      }
      pendingDecision = null;
      checkedSettlement = result;
      observedSettlement = null;
      decisionPages = null;
      if (concernDraft?.submitted && same(concernDraft.submitted, request)) {
        if (committed) concernDraft = null;
        else concernDraft.submitted = undefined;
      }
      if (committed) {
        const decision = result.decision;
        if (attempt && currentPages && attempt.settlementRevision <= request.settlementRevision) {
          attempt = { ...attempt, decision, pendingDecision: null, decisionRecovery: result,
            checks: decision.checks, findings: decision.findings,
            settlementRevision: request.settlementRevision + (request.disposition.kind === 'incomplete' ? 1 : 0) };
        }
        if (!currentPages) {
          positionProblem = true;
          pageMessage = 'The original decision is confirmed. Check the current inspection before making another decision.';
          render();
          announceInspection(pageMessage);
          return;
        }
        if (attempt) recoverDecision(attempt);
        render();
        announceInspection(request.disposition.kind === 'reviewed'
          ? `${decision.reviewer.name} reviewed all ${decision.pageCount} actual pages of version ${binding.fileVersionId}. ${decision.reviewer.time}`
          : 'Incomplete review recorded.');
      } else if (result.outcome === 'refused') {
        positionProblem = true;
        decisionMessage = `${reasons[result.reason]} Check the inspection before making another decision.`;
        render();
        announceInspection(decisionMessage);
      }
    } catch {
      if (stillActive(ticket)) {
        render('check-decision');
        announce('The review decision is unconfirmed. Check the original decision.');
      }
    } finally {
      if (stillActive(ticket)) setWorking(false);
    }
  }

  async function returnToEditor() {
    if (!writer || disposed || working) return;
    const ticket = ++operationTicket;
    setWorking(true);
    announce('Opening the original opportunity in the editor…');
    let result: 'opened' | 'unavailable';
    try { result = await writer.returnToEditor(binding.opportunity); } catch { result = 'unavailable'; }
    if (!stillActive(ticket)) return;
    setWorking(false);
    if (result === 'unavailable') announce('The original opportunity is unavailable in the editor. Return to the saved document or continue inspecting.');
  }

  const back = button(navigation, 'back', 'Return to saved document', leave);
  const checkControl = readOnly ? back : button(navigation, 'check', 'Check inspection', control => void check(control));
  render();
  if (readOnly) void openSavedPages();
  else void check();
  return { dispose, submitAdmission: (request: AdmissionRequest) => submitAdmission(request) };
}
