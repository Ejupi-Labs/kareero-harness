// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  requiredChecks,
  type AdmissionCheck,
  type AdmissionContinuation,
  type AdmissionReadback,
  type AdmissionRefusal,
  type AdmissionRequest,
  type AdmissionResult,
  type AttemptReadback,
  type Decision,
  type DecisionReadback,
  type DecisionRequest,
  type DisplayPage,
  type Finding,
  type InspectionService,
  type PageCheck,
  type PageSet,
  type PositionReservation,
  type PositionWrite,
  type ResumePosition,
  type SavedBinding,
} from './saved-cv-inspection-contract';
import { mountSavedCvInspection, mountSavedCvPages } from './saved-cv-inspection-view';

const hash = (digit: string) => digit.repeat(64);
const review = { operationId: 'approved-retained-review', reviewDigest: hash('a') };
const binding: SavedBinding = {
  opportunity: {
    goalId: 'orchard-archive', context: { kind: 'panta', pantaContextId: 'retained-context' },
    assessmentId: 'assessment', vacancyId: 'archive-opportunity', postingIndex: 0,
    selectionRevision: hash('b'),
    observation: {
      authority: 'synthetic', tenant: 'sample', postingId: 'archive-assistant', verificationId: 'observation',
      responseSha256: hash('c'), contentSha256: hash('d'), textSha256: hash('e'),
    },
  },
  review, generatedOrigin: review, fileVersionId: 'sixth-export', filename: 'Archive assistant CV.docx',
  format: 'docx', interpretation: 'document', byteLength: 900, contentDigest: hash('f'),
  lineage: { kind: 'draft', claimId: 'current-claim', draftId: 'archive-draft', root: review,
    revisionId: 'sixth-edit', parentRevisionId: 'fifth-edit', exportedReview: review },
};

const attempts = {
  predecessor: 'failed-predecessor',
  winner: 'admitted-winner',
  successor: 'newly-confirmed-attempt',
};

const lastPassage = 'Checked every shelf of the café archive, including the final inventory tray.';
const image = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAA4QAAASwAQAAAACLebmjAAAAm0lEQVR42u3BMQEAAADCoPVPbQdvoAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOA3Fn4AAXBI6kIAAAAASUVORK5CYII=';
const alternateImage = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAA4QAAASwAQAAAACLebmjAAAAJHRFWHREZXNjcmlwdGlvbgBTeW50aGV0aWMgYWx0ZXJuYXRlIHBhZ2XP+KS2AAAAm0lEQVR42u3BMQEAAADCoPVPbQdvoAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOA3Fn4AAXBI6kIAAAAASUVORK5CYII=';
const narrowImage = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAA4MAAASwAQAAAABppaLaAAAAm0lEQVR42u3BMQEAAADCoPVPbQdvoAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOA3Fn4AAXBI6kIAAAAASUVORK5CYII=';
const shortImage = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAA4QAAASvAQAAAAB5+QntAAAAm0lEQVR42u3BAQ0AAADCoPdPbQ8HFAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD8GFgwAAeMGgasAAAAASUVORK5CYII=';
const reviewer = { name: 'Synthetic reviewer', time: '2026-01-03T08:15:00Z' };
const editor = 'Editor receipt';
const history = 'Document review history';
const directions = [[editor, history], [history, editor]] as const;
const mountedViews = new Set<Pick<ReturnType<typeof mountSavedCvInspection>, 'dispose'>>();
const actionPairs = [
  ['start', 'start'], ['start', 'retry'], ['retry', 'start'], ['retry', 'retry'],
] as const;
const uninspected = { outcome: 'uninspected' } as const;

const flush = async () => { for (let i = 0; i < 48; i++) await Promise.resolve(); };
const deferred = <T>() => {
  let resolve!: (value: T) => void;
  let reject!: () => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = () => no(new Error('Synthetic reply lost'));
  });
  return { promise, resolve, reject };
};

function request(id: string, predecessor?: string): AdmissionRequest {
  return { operationId: id, binding, intent: predecessor
    ? { action: 'retry', expectedPredecessor: predecessor } : { action: 'start' } };
}

function attempt(operation: AdmissionRequest, id: string, stage: AttemptReadback['stage'] = 'admitted'): AttemptReadback {
  return {
    request: operation, attemptId: id, requestedConfiguration: hash('1'), configurationCurrent: true,
    reservationDigest: null, stage,
    status: { kind: 'open' }, retryEligible: false, textEvidence: null, textEvidenceCurrent: false, pages: null,
    position: null, positionRevision: 0, checks: [], findings: [], settlementRevision: 0, evidenceCurrent: false,
    decision: null, pendingDecision: null, decisionRecovery: null,
  };
}

function reserved(original: AdmissionRequest, attemptId = 'original-attempt') {
  const continuation: AdmissionContinuation = {
    request: original, attemptId, requestedConfiguration: hash('1'), reservationDigest: hash('2'),
  };
  return { outcome: `${original.intent.action}_reserved` as const, continuation };
}

function reservedAttempt(proof: AdmissionContinuation): AttemptReadback {
  return { ...attempt(proof.request, proof.attemptId),
    requestedConfiguration: proof.requestedConfiguration, reservationDigest: proof.reservationDigest };
}

function failed(value: AttemptReadback, cleanup: 'unknown' | 'exited' | 'contained'): AttemptReadback {
  return { ...value, stage: 'rendering', status: { kind: 'ended', reason: 'render_failed', cleanup },
    retryEligible: cleanup !== 'unknown' };
}

function priorAttempt() {
  return failed(attempt(request('initial-failed-start'), attempts.predecessor), 'exited');
}

function pages(attemptId: string): PageSet {
  const component = { name: 'Synthetic component', version: '1', artifactDigest: hash('0') };
  return {
    key: { attemptId, outputDigest: hash('2'), pageSetDigest: hash('3'), comparisonDigest: hash('4'), coverageDigest: hash('5') },
    render: { configurationDigest: hash('1'), renderer: component, decoder: component,
      decoderLibrary: component, effectiveFonts: [
        { face: component, faceIndex: 0, role: 'regular' }, { face: component, faceIndex: 1, role: 'bold' },
      ], outputFormat: 'pdf' },
    pages: [
      { key: { ordinal: 1, imageDigest: hash('6'), textDigest: hash('7') }, width: 900, height: 1200 },
      { key: { ordinal: 2, imageDigest: hash('8'), textDigest: hash('9') }, width: 900, height: 1200 },
    ],
    textMatches: true, coverageComplete: true,
  };
}

function readyAttempt(value = attempt(request('page-inspection'), 'exact-page-attempt')): AttemptReadback {
  const set = pages(value.attemptId);
  return {
    ...value, stage: 'pages_ready', status: { kind: 'finished' }, pages: set, evidenceCurrent: true, textEvidenceCurrent: true,
    textEvidence: { attemptId: value.attemptId, inputDigest: binding.contentDigest,
      outputDigest: set.key.outputDigest, orderedTextDigest: hash('0'), comparisonDigest: set.key.comparisonDigest, matches: true },
  };
}

function positionOrder(operationId: string, revision: number) {
  return { operationId, revision, visitId: expect.any(String) };
}

const confirmed = (value: AttemptReadback): AdmissionReadback => ({ outcome: 'confirmed', attempt: value });

function checked(set: PageSet): PageCheck[] {
  return set.pages.flatMap(({ key }) =>
    requiredChecks(key.ordinal, set.pages.length).map(kind => ({ page: key, kind, state: 'completed' })));
}

function service(initial: AdmissionReadback = uninspected): InspectionService {
  const issued = new Map<string, { revision: number; visitId?: string }>();
  if (initial.outcome === 'confirmed') issued.set(initial.attempt.attemptId, { revision: initial.attempt.positionRevision });
  return {
    check: vi.fn<InspectionService['check']>().mockResolvedValue(initial),
    admit: vi.fn<InspectionService['admit']>().mockResolvedValue({ outcome: 'refused', reason: 'inspection_state_unreadable' }),
    continueAdmission: vi.fn<InspectionService['continueAdmission']>().mockResolvedValue({
      outcome: 'refused', reason: 'inspection_state_unreadable',
    }),
    readText: vi.fn<InspectionService['readText']>(async (_, evidence) => ({ evidence, orderedText: lastPassage })),
    readPage: vi.fn<InspectionService['readPage']>(async (_, position) => ({
      ...pages(position.evidence.attemptId).pages[position.page.ordinal - 1],
      evidence: position.evidence, imageData: image, text: position.page.ordinal === 1 ? 'Café archive assistant' : lastPassage,
    })),
    reservePosition: vi.fn<InspectionService['reservePosition']>(async (_, position, operationId, expectedRevision, visit) => {
      const { attemptId } = position.evidence;
      const previous = issued.get(attemptId) ?? { revision: 0 };
      if (expectedRevision !== previous.revision && (!visit.predecessorId || visit.predecessorId !== previous.visitId)) {
        return { outcome: 'refused', reason: 'revision_changed' };
      }
      const order = { operationId, revision: previous.revision + 1, visitId: visit.id };
      issued.set(attemptId, order);
      return { outcome: 'reserved', position, order };
    }),
    savePosition: vi.fn<InspectionService['savePosition']>(async (_, position, order) => ({ outcome: 'saved', position, order })),
    recordCheck: vi.fn<InspectionService['recordCheck']>().mockResolvedValue({ outcome: 'unconfirmed', reason: 'evidence_unconfirmed' }),
    decide: vi.fn<InspectionService['decide']>().mockResolvedValue({ outcome: 'unconfirmed', reason: 'operation_unobserved' }),
    checkDecision: vi.fn<InspectionService['checkDecision']>().mockResolvedValue({ outcome: 'unconfirmed', reason: 'operation_unobserved' }),
    returnToEditor: vi.fn<InspectionService['returnToEditor']>().mockResolvedValue('unavailable'),
  };
}

function mount(entry: string, supplied: InspectionService, ...ids: string[]) {
  return mountWithAdmission(entry, supplied, undefined, ...ids);
}

function mountWithAdmission(entry: string, supplied: InspectionService, retained?: AdmissionRequest | AdmissionRefusal, ...ids: string[]) {
  return mountIn(document, entry, supplied, retained, ids);
}

function mountIn(doc: Document, entry: string, supplied: InspectionService, retained?: AdmissionRequest | AdmissionRefusal,
  ids: string[] = [], inspected = binding) {
  const recovery = retained && 'request' in retained ? { refusedAdmission: retained } : { pendingAdmission: retained };
  const wrapper = doc.createElement('main');
  const title = doc.createElement('h2');
  title.textContent = entry;
  title.tabIndex = -1;
  const origin = doc.createElement('button');
  origin.textContent = `Inspect exported CV from ${entry}`;
  const root = doc.createElement('div');
  wrapper.append(title, origin, root);
  doc.body.append(wrapper);
  origin.focus();
  let nextId = 0;
  const back = vi.fn();
  const view = mountSavedCvInspection(root, { binding: inspected, service: supplied, ...recovery,
    makeId: () => ids[nextId++] ?? `local-operation-${nextId}`,
    returnFocus: () => origin, returnHeading: () => title, onBack: back });
  mountedViews.add(view);
  const control = (id: string) => root.querySelector<HTMLButtonElement>(`[data-inspection-control="${id}"]`);
  const status = () => root.querySelector('[role="status"]')!.textContent;
  return { root, title, origin, back, view, control, status };
}

type Mounted = ReturnType<typeof mount>;

function press(app: Pick<Mounted, 'root' | 'control'>, id: string, key: 'Enter' | ' ' = 'Enter') {
  const element = app.control(id);
  expect(element, id).not.toBeNull();
  expect(element!.disabled, id).toBe(false);
  element!.focus();
  expect(app.root.ownerDocument.activeElement).toBe(element);
  // jsdom dispatches the keyboard event but leaves the native button activation to the caller.
  if (element!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))) element!.click();
}

function operate(app: Mounted, action: 'start' | 'retry') {
  if (action === 'retry') press(app, 'retry');
  press(app, action === 'start' ? 'start' : 'confirm-retry');
}

function expectIdentity(app: Mounted, value: AttemptReadback) {
  for (const text of [app.root.textContent, app.status()]) {
    expect(text).toContain(value.request.operationId);
    expect(text).toContain(value.attemptId);
    if (value.request.intent.action === 'retry') expect(text).toContain(value.request.intent.expectedPredecessor);
  }
  expect(app.root.textContent).toContain(binding.fileVersionId);
}

// jsdom does not load image data. Simulate browser events and intrinsic geometry
// on each image instance, without changing its layout dimensions.
const imageOutcomes = new Map<string, (element: HTMLImageElement) => void>();

function completeImageLoad(element: HTMLImageElement, width = 900, height = 1200) {
  Object.defineProperties(element, {
    naturalWidth: { value: width, configurable: true },
    naturalHeight: { value: height, configurable: true },
  });
  element.dispatchEvent(new Event('load'));
}

beforeEach(() => {
  const setSource = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, 'src')!.set!;
  vi.spyOn(HTMLImageElement.prototype, 'src', 'set').mockImplementation(function (this: HTMLImageElement, source) {
    setSource.call(this, source);
    queueMicrotask(() => {
      const outcome = imageOutcomes.get(source);
      if (outcome) outcome(this);
      else if (source === image) completeImageLoad(this);
    });
  });
});

afterEach(() => {
  for (const view of mountedViews) view.dispose();
  mountedViews.clear();
  document.body.replaceChildren();
  imageOutcomes.clear();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function expectPassive(supplied: InspectionService, admissions = 0, continuations = 0) {
  expect(supplied.admit).toHaveBeenCalledTimes(admissions);
  expect(supplied.continueAdmission).toHaveBeenCalledTimes(continuations);
  expect(supplied.savePosition).not.toHaveBeenCalled();
  expect(supplied.recordCheck).not.toHaveBeenCalled();
  expect(supplied.decide).not.toHaveBeenCalled();
  expect(supplied.returnToEditor).not.toHaveBeenCalled();
}

describe('read-only earlier pages', () => {
  function open(boundary: InspectionService, known = readyAttempt()) {
    const origin = document.createElement('button');
    origin.textContent = 'View saved pages';
    const title = document.createElement('h2');
    title.tabIndex = -1;
    const root = document.createElement('div');
    document.body.append(title, origin, root);
    origin.focus();
    const back = vi.fn();
    const view = mountSavedCvPages(root, {
      binding, readOnly: { request: known.request, evidence: known.pages!.key, textEvidence: known.textEvidence! },
      service: boundary, returnFocus: () => origin, returnHeading: () => title, onBack: back,
    });
    mountedViews.add(view);
    const control = (id: string) => root.querySelector<HTMLButtonElement>(`[data-inspection-control="${id}"]`);
    return { root, view, control, title, back, origin, status: () => root.querySelector('[role="status"]')!.textContent };
  }

  function noWrites(boundary: InspectionService) {
    expectPassive(boundary);
    expect(boundary.reservePosition).not.toHaveBeenCalled();
    expect(boundary.checkDecision).not.toHaveBeenCalled();
  }

  it('opens the actual earlier file at page one and keeps navigation, zoom and position local to this visit', async () => {
    const saved = readyAttempt();
    saved.position = { evidence: saved.pages!.key, page: saved.pages!.pages[1].key };
    saved.positionRevision = 4;
    const boundary = service(confirmed(saved));
    const app = open(boundary);
    expect(app.view).not.toHaveProperty('submitAdmission');
    await flush();
    expect(boundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'original_operation', request: saved.request });
    expect(boundary.readText).toHaveBeenCalledWith(binding, saved.textEvidence);
    expect(app.root.querySelector('h1')?.textContent).toBe('Saved CV pages');
    expect(app.root.textContent).toContain(binding.filename);
    expect(app.root.textContent).toContain(binding.fileVersionId);
    expect(app.root.textContent).toContain('Viewing these pages does not record a review.');
    expect([...app.root.querySelectorAll('button')].map(button => button.dataset.inspectionControl)).toEqual([
      'back', 'previous', 'next', 'fit', 'zoom-in', 'zoom-out', 'pan-left', 'pan-right', 'pan-up', 'pan-down',
    ]);
    expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 2');
    expect(app.root.querySelector('pre')?.textContent).toBe('Café archive assistant');
    press(app, 'zoom-in');
    expect(app.root.querySelector('img')?.style.width).toBe('125%');
    press(app, 'pan-right');
    press(app, 'fit');
    expect(app.root.querySelector('img')?.style.width).toBe('100%');
    press(app, 'next', ' ');
    expect(app.root.querySelector('img,pre')).toBeNull();
    await flush();
    expect(app.status()).toContain('Page 2 of 2');
    expect(app.root.querySelector('pre')?.textContent).toBe(lastPassage);
    expect(document.activeElement).toBe(app.control('previous'));
    press(app, 'previous');
    await flush();
    expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 2');
    expect(document.activeElement).toBe(app.control('next'));
    press(app, 'back');
    expect(app.back).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe(app.origin);
    expect(saved.positionRevision).toBe(4);
    noWrites(boundary);
  });

  it.each([
    ['no inspection', uninspected],
    ['unfinished conversion', confirmed(attempt(request('page-inspection'), 'exact-page-attempt'))],
    ['ended conversion', confirmed(priorAttempt())],
    ['a pending Start', reserved(request('page-inspection'))],
    ['an old configuration', confirmed({ ...readyAttempt(), configurationCurrent: false })],
    ['missing page evidence', confirmed({ ...readyAttempt(), evidenceCurrent: false })],
    ['missing text evidence', confirmed({ ...readyAttempt(), textEvidenceCurrent: false })],
    ['a sibling operation', confirmed(readyAttempt(attempt(request('other-save'), 'exact-page-attempt')))],
    ['a sibling attempt', confirmed(readyAttempt(attempt(request('page-inspection'), 'another-attempt')))],
    ['same contents under another version', confirmed({ ...readyAttempt(),
      request: { ...readyAttempt().request, binding: { ...binding, fileVersionId: 'earlier-version' } } })],
    ['a different page set', confirmed({ ...readyAttempt(), pages: { ...pages('exact-page-attempt'),
      key: { ...pages('exact-page-attempt').key, pageSetDigest: hash('f') } } })],
    ['a different text comparison', confirmed({ ...readyAttempt(),
      textEvidence: { ...readyAttempt().textEvidence!, orderedTextDigest: hash('f') } })],
  ] as const)('offers a safe return for %s without mounting inspection actions', async (_, result) => {
    const boundary = service(result);
    const app = open(boundary);
    await flush();
    expect(app.status()).toContain('Return to saved document');
    expect(app.root.querySelectorAll('button')).toHaveLength(1);
    expect(app.root.querySelector('img,pre')).toBeNull();
    expect(boundary.readPage).not.toHaveBeenCalled();
    expect(boundary.readText).not.toHaveBeenCalled();
    app.origin.remove();
    press(app, 'back');
    expect(document.activeElement).toBe(app.title);
    noWrites(boundary);
  });

  it.each(['text', 'page', 'size', 'missing', 'offline'])('withholds unverified %s and never substitutes another page', async problem => {
    const boundary = service(confirmed(readyAttempt()));
    if (problem === 'text') vi.mocked(boundary.readText).mockResolvedValue(null);
    if (problem === 'offline') vi.mocked(boundary.check).mockRejectedValue(new Error('not available'));
    if (problem === 'missing') vi.mocked(boundary.readPage).mockResolvedValue(null);
    if (problem === 'size') imageOutcomes.set(image, img => completeImageLoad(img, 895, 1200));
    if (problem === 'page') vi.mocked(boundary.readPage).mockImplementation(async (_, position) => ({
      ...pages(position.evidence.attemptId).pages[1], evidence: position.evidence, imageData: image, text: lastPassage,
    }));
    const app = open(boundary);
    await flush();
    expect(app.status()).toContain('Return to saved document');
    expect(app.root.querySelector('img,pre')).toBeNull();
    expect(app.root.querySelectorAll('button')).toHaveLength(1);
    noWrites(boundary);
  });

  it('keeps focus on a later choice when a page arrives and ignores the last read after returning', async () => {
    const boundary = service(confirmed(readyAttempt()));
    const reply = deferred<DisplayPage | null>();
    const app = open(boundary);
    await flush();
    vi.mocked(boundary.readPage).mockReturnValueOnce(reply.promise);
    press(app, 'next');
    await flush();
    app.control('back')!.focus();
    reply.resolve({ ...pages('exact-page-attempt').pages[1], evidence: readyAttempt().pages!.key, imageData: image, text: lastPassage });
    await flush();
    expect(document.activeElement).toBe(app.control('back'));
    const delayed = deferred<DisplayPage | null>();
    vi.mocked(boundary.readPage).mockReturnValueOnce(delayed.promise);
    press(app, 'previous');
    await flush();
    press(app, 'back');
    app.root.textContent = 'Current draft';
    app.title.focus();
    delayed.resolve({ ...pages('exact-page-attempt').pages[0], evidence: readyAttempt().pages!.key, imageData: image, text: 'Old' });
    await flush();
    expect(app.root.textContent).toBe('Current draft');
    expect(document.activeElement).toBe(app.title);
    noWrites(boundary);
  });
});

describe('saved CV inspection admission recovery', () => {
  it.each([editor, history])('recovers cold Start without a remembered operation and deliberately continues it in %s', async entry => {
    await recoverColdReservation(entry, 'start');
  });

  it.each([editor, history])('recovers cold Retry without a remembered operation and deliberately continues it in %s', async entry => {
    await recoverColdReservation(entry, 'retry');
  });

  async function recoverColdReservation(entry: string, action: 'start' | 'retry') {
    const original = request('original-reservation', action === 'retry' ? attempts.predecessor : undefined);
    const proof = reserved(original, 'original-reserved-attempt');
    const winner = reservedAttempt(proof.continuation);
    const boundary = service(proof);
    vi.mocked(boundary.continueAdmission).mockResolvedValueOnce({ outcome: 'admitted', attempt: winner });
    const view = mount(entry, boundary);
    await flush();
    expect(boundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
    expect(document.activeElement).toBe(view.root.querySelector('h1'));
    expect(view.status()).toContain(original.operationId);
    expect(view.status()).toContain(winner.attemptId);
    if (original.intent.action === 'retry') expect(view.status()).toContain(original.intent.expectedPredecessor);
    expect(view.control('start')).toBeNull();
    expect(view.control('retry')).toBeNull();
    expectPassive(boundary);
    press(view, `continue-${action}`, ' ');
    await flush();
    expect(boundary.continueAdmission).toHaveBeenCalledExactlyOnceWith(proof.continuation);
    expectPassive(boundary, 0, 1);
    expectIdentity(view, winner);
  }

  it.each([editor, history])('calls the distinct continuation boundary for a known original operation in %s', async entry => {
    const original = request('known-reservation');
    const proof = reserved(original, 'known-reserved-attempt');
    const winner = reservedAttempt(proof.continuation);
    const boundary = service(proof);
    vi.mocked(boundary.continueAdmission).mockResolvedValueOnce({ outcome: 'admitted', attempt: winner });
    const view = mountWithAdmission(entry, boundary, original);
    await flush();
    expectPassive(boundary);
    press(view, 'continue-start');
    await flush();
    expect(boundary.continueAdmission).toHaveBeenCalledExactlyOnceWith(proof.continuation);
    expectPassive(boundary, 0, 1);
    expectIdentity(view, winner);
  });

  it.each([editor, history].flatMap(entry => (['start', 'retry'] as const).map(action => [entry, action] as const)))(
    'keeps the original %s entry %s held until its frozen configuration returns',
    async (entry, action) => {
      const original = request('original-reservation', action === 'retry' ? attempts.predecessor : undefined);
      const proof = reserved(original);
      const boundary = service({ outcome: 'reservation_held', reservation: proof.continuation,
        publicationFenced: false, reason: 'configuration_unavailable' });
      const view = mount(entry, boundary);
      await flush();
      expect(boundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(view.status()).toContain(original.operationId);
      expect(view.status()).toContain('The original render configuration is unavailable.');
      expect(view.control(`continue-${action}`)).toBeNull();
      expect(view.control('start')).toBeNull();
      expect(view.control('retry')).toBeNull();
      expectPassive(boundary);
      vi.mocked(boundary.check).mockResolvedValueOnce(proof);
      press(view, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_reservation', reservation: proof.continuation });
      expect(document.activeElement).toBe(view.control(`continue-${action}`));
      expect(view.status()).toContain(proof.continuation.attemptId);
      expectPassive(boundary);
    },
  );

  it.each([editor, history].flatMap(entry => (['start', 'retry'] as const).map(action => ({ entry, action }))))(
    'announces the exact fenced $action while cold $entry withholds Continue and execution',
    async ({ entry, action }) => {
      const original = request('fenced-reservation', action === 'retry' ? attempts.predecessor : undefined);
      const proof = reserved(original, 'fenced-attempt').continuation;
      const held = { outcome: 'reservation_held', reservation: proof, publicationFenced: true,
        reason: 'inspection_state_unreadable' } as const;
      const boundary = service(held);
      const view = mount(entry, boundary);
      await flush();
      expect(boundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(view.status()).toContain(original.operationId);
      expect(view.status()).toContain('Local admission is unconfirmed.');
      expect(view.control('start')).toBeNull();
      expect(view.control('retry')).toBeNull();
      expect(view.control(`continue-${action}`)).toBeNull();
      expect(view.control('editor')).toBeNull();
      press(view, 'check', ' ');
      await flush();
      expect(document.activeElement).toBe(view.control('check'));
      expect(boundary.check).toHaveBeenCalledTimes(2);
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_reservation', reservation: proof });
      vi.mocked(boundary.check).mockResolvedValueOnce({ outcome: `${action}_reserved`, continuation: proof });
      press(view, 'check');
      await flush();
      expect(view.control(`continue-${action}`)).toBeNull();
      expect(boundary.check).toHaveBeenCalledTimes(3);
      expect(boundary.readPage).toHaveBeenCalledTimes(0);
      expect(boundary.readText).toHaveBeenCalledTimes(0);
      expectPassive(boundary);
      expect(view.status()).toContain(proof.attemptId);
    },
  );

  const substitutedReadbacks = [editor, history].flatMap(entry =>
    (['start', 'retry'] as const).flatMap(action => (['reserved', 'confirmed'] as const)
      .map(outcome => ({ entry, action, outcome }))));

  it.each(substitutedReadbacks)(
    'holds the verified original $action across substituted $outcome reads in $entry',
    async ({ entry, action, outcome }) => {
      const original = request('original-reservation', action === 'retry' ? attempts.predecessor : undefined);
      const proof = reserved(original);
      const winner = reservedAttempt(proof.continuation);
      const boundary = service(proof);
      const view = mount(entry, boundary);
      await flush();
      press(view, `continue-${action}`);
      await flush();
      expect(boundary.continueAdmission).toHaveBeenCalledExactlyOnceWith(proof.continuation);
      for (const substitution of [
        { attemptId: 'substituted-attempt' },
        { requestedConfiguration: hash('3') },
        { reservationDigest: hash('4') },
      ]) {
        const reply: AdmissionReadback = outcome === 'reserved'
          ? { ...proof, continuation: { ...proof.continuation, ...substitution } }
          : confirmed({ ...winner, ...substitution });
        vi.mocked(boundary.check).mockResolvedValueOnce(reply);
        press(view, 'check', ' ');
        await flush();
        expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_reservation', reservation: proof.continuation });
        expect.soft(view.control(`continue-${action}`), JSON.stringify(substitution)).toBeNull();
        expect.soft(view.control('editor'), JSON.stringify(substitution)).toBeNull();
        expect.soft(view.status()).toContain('Check this saved version');
        expect.soft(view.status()).toContain(original.operationId);
        expect.soft(view.status()).toContain(winner.attemptId);
        expect.soft(view.root.textContent).not.toContain('substituted-attempt');
        expect.soft(document.activeElement).toBe(view.control('check'));
        expectPassive(boundary, 0, 1);
      }
      const unverified: AdmissionReadback[] = [
        { outcome: 'unconfirmed', reason: 'inspection_state_unreadable' },
        { outcome: 'operation_absent', request: original },
        { outcome: 'reservation_held', reservation: { ...proof.continuation, attemptId: 'substituted-attempt' },
          publicationFenced: true, reason: 'inspection_state_unreadable' },
      ];
      for (const reply of unverified) {
        const previousChecks = vi.mocked(boundary.check).mock.calls.length;
        vi.mocked(boundary.check).mockResolvedValueOnce(reply);
        press(view, 'check');
        await flush();
        expect(boundary.check).toHaveBeenCalledTimes(previousChecks + 1);
        expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_reservation', reservation: proof.continuation });
        expect(view.status()).toContain(winner.attemptId);
        expect(view.root.textContent).not.toContain('substituted-attempt');
        expect(view.control(`continue-${action}`)).toBeNull();
        expectPassive(boundary, 0, 1);
      }
      vi.mocked(boundary.check).mockResolvedValueOnce(proof);
      press(view, 'check');
      await flush();
      expect(view.control(`continue-${action}`)).not.toBeNull();
      const replay = { ...winner, configurationCurrent: false };
      vi.mocked(boundary.continueAdmission).mockResolvedValueOnce({ outcome: 'replay', attempt: replay });
      press(view, `continue-${action}`);
      await flush();
      expectIdentity(view, winner);
      expect(view.status()).toContain('The original inspection is shown.');
      expect(view.status()).toContain('The original render configuration is unavailable.');
      vi.mocked(boundary.check).mockResolvedValueOnce(confirmed(replay));
      press(view, 'check');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_reservation', reservation: proof.continuation });
      expectIdentity(view, replay);
      expect(view.control(`continue-${action}`)).toBeNull();
      expect(vi.mocked(boundary.continueAdmission).mock.calls).toEqual([[proof.continuation], [proof.continuation]]);
      expectPassive(boundary, 0, 2);
    },
  );

  it.each([editor, history])('holds a Continue reply for a substituted reserved attempt or configuration in %s', async entry => {
    const original = request('original-reservation');
    const proof = reserved(original);
    const winner = reservedAttempt(proof.continuation);
    const boundary = service(proof);
    const view = mount(entry, boundary);
    await flush();
    for (const [index, substituted] of [
      { ...winner, attemptId: 'substituted-attempt' },
      { ...winner, requestedConfiguration: hash('3') },
    ].entries()) {
      vi.mocked(boundary.continueAdmission).mockResolvedValueOnce({ outcome: 'admitted', attempt: substituted });
      press(view, 'continue-start');
      await flush();
      expect(view.control('continue-start')).toBeNull();
      expect(view.status()).toContain('The original operation could not be confirmed.');
      expect(view.control('editor')).toBeNull();
      expectPassive(boundary, 0, index + 1);
      press(view, 'check');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_reservation', reservation: proof.continuation });
    }
  });

  it.each([editor, history].flatMap(entry => (['retry', 'editor'] as const).map(control => [entry, control] as const)))(
    'keeps the later in-panel %s entry control %s through delayed Check',
    async (entry, id) => {
      const current = confirmed(priorAttempt());
      const boundary = service(current);
      const view = mount(entry, boundary);
      await flush();
      const check = deferred<AdmissionReadback>();
      vi.mocked(boundary.check).mockReturnValueOnce(check.promise);
      press(view, 'check', ' ');
      view.control(id)!.focus();
      expect(document.activeElement).toBe(view.control(id));
      check.resolve(current);
      await flush();
      expect(view.status()).toContain('Inspection confirmed.');
      expect(view.control(id)?.disabled).toBe(false);
      expect(document.activeElement).toBe(view.control(id));
      expectPassive(boundary);
    },
  );

  const phases = [
    { name: 'admitted before launch', stage: 'admitted', lost: false },
    { name: 'lost reply before launch', stage: 'admitted', lost: true },
    { name: 'active conversion', stage: 'rendering', lost: false },
    { name: 'lost reply after launch', stage: 'rendering', lost: true },
    { name: 'unknown cleanup', stage: 'rendering', end: 'render_failed' },
    { name: 'late result after timeout', stage: 'rendering', end: 'timed_out' },
    { name: 'late result after interruption', stage: 'rendering', end: 'interrupted' },
  ] as const;

  it.each(phases)('recovers the original from both entries with $name for each competing action pair', async phase => {
    for (const [origin, competitor] of directions) {
      for (const [originalAction, freshAction] of actionPairs) {
        const earlier = originalAction === 'retry' ? priorAttempt() : null;
        const initial = earlier ? confirmed(earlier) : uninspected;
        const originalService = service(initial);
        const staleService = service(initial);
        const originalRequest = request('original-operation', earlier?.attemptId);
        const fresh = request('fresh-competing-operation', freshAction === 'retry' ? earlier?.attemptId ?? attempts.winner : undefined);
        const live = attempt(originalRequest, attempts.winner, phase.stage);
        const original: AttemptReadback = 'end' in phase
          ? { ...live, status: { kind: 'ended', cleanup: 'unknown', reason: phase.end } } : live;
        if ('lost' in phase && phase.lost) {
          vi.mocked(originalService.admit).mockRejectedValueOnce(new Error('Original acknowledgement lost'));
        } else vi.mocked(originalService.admit).mockResolvedValueOnce({ outcome: 'admitted', attempt: original });
        vi.mocked(staleService.admit).mockResolvedValueOnce({ outcome: 'existing', attempt: original });

        const entry = mount(origin, originalService, originalRequest.operationId);
        const stale = mount(competitor, staleService, fresh.operationId);
        await flush();
        operate(entry, originalAction);
        await flush();
        expect(originalService.admit).toHaveBeenCalledExactlyOnceWith(originalRequest);
        const standardControl = freshAction === 'start' ? !earlier : !!earlier;
        if (standardControl) operate(stale, freshAction);
        else {
          expect(stale.control(freshAction)).toBeNull();
          await stale.view.submitAdmission(fresh);
        }
        await flush();
        expect(staleService.admit).toHaveBeenCalledExactlyOnceWith(fresh);
        expectIdentity(stale, original);
        expect(stale.control('start')).toBeNull();
        expect(stale.control('retry')).toBeNull();

        vi.mocked(staleService.check).mockResolvedValue(confirmed(original));
        press(stale, 'check', ' ');
        await flush();
        expect(staleService.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: originalRequest });
        expect(staleService.savePosition).not.toHaveBeenCalled();
        expect(staleService.decide).not.toHaveBeenCalled();
        if ('lost' in phase && phase.lost) {
          vi.mocked(originalService.check).mockResolvedValue(confirmed(original));
          press(entry, 'check');
          await flush();
          expectIdentity(entry, original);
          expect(originalService.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: originalRequest });
        }
        entry.view.dispose();
        stale.view.dispose();
      }
    }
  });

  it.each(directions)('forces fresh refusal from %s to %s and restores keyboard focus for both Start and Retry', async (origin, competitor) => {
    for (const [originalAction, freshAction] of actionPairs) {
      const earlier = originalAction === 'retry' ? priorAttempt() : null;
      const initial = earlier ? confirmed(earlier) : uninspected;
      const originalService = service(initial);
      const staleService = service(initial);
      const originalRequest = request('lost-original', earlier?.attemptId);
      const fresh = request('fresh-unavailable', freshAction === 'retry' ? earlier?.attemptId ?? attempts.winner : undefined);
      const original = attempt(originalRequest, attempts.winner, 'text_compared');
      original.textEvidence = { attemptId: original.attemptId, inputDigest: binding.contentDigest,
        outputDigest: hash('2'), orderedTextDigest: hash('0'), comparisonDigest: hash('4'), matches: true };
      original.textEvidenceCurrent = true;
      const lost = deferred<AdmissionResult>();
      vi.mocked(originalService.admit).mockReturnValueOnce(lost.promise);
      const originalView = mount(origin, originalService, originalRequest.operationId);
      const stale = mount(competitor, staleService, fresh.operationId);
      await flush();
      operate(originalView, originalAction);
      lost.reject();
      await flush();
      expect(originalService.admit).toHaveBeenCalledExactlyOnceWith(originalRequest);
      const refused = deferred<AdmissionResult>();
      vi.mocked(staleService.admit).mockReturnValueOnce(refused.promise);
      if (freshAction === originalAction) {
        operate(stale, freshAction);
        expect(document.activeElement).toBe(stale.control(freshAction === 'start' ? 'start' : 'confirm-retry'));
      } else {
        expect(stale.control(freshAction)).toBeNull();
        stale.control(originalAction)!.focus();
        void stale.view.submitAdmission(fresh);
      }
      refused.resolve({ outcome: 'refused', reason: 'inspection_state_unreadable' });
      await flush();
      expect(staleService.admit).toHaveBeenCalledExactlyOnceWith(fresh);
      expect(stale.root.textContent).toContain(binding.fileVersionId);
      expect(stale.root.textContent).not.toContain(originalRequest.operationId);
      expect(stale.status()).toContain('The original inspection could not be read.');
      expect(stale.control('start')).toBeNull();
      expect(stale.control('retry')).toBeNull();
      expect(document.activeElement).toBe(stale.control('check'));

      vi.mocked(staleService.check).mockResolvedValueOnce({ outcome: 'unconfirmed', reason: 'admission_ambiguous' });
      press(stale, 'check', ' ');
      await flush();
      expect(stale.status()).toContain('could not be uniquely verified');
      expect(staleService.check).toHaveBeenLastCalledWith(freshAction === 'retry'
        ? { kind: 'admission_winner', request: fresh } : { kind: 'saved_binding', binding });
      vi.mocked(staleService.check).mockResolvedValue(confirmed(original));
      press(stale, 'check', ' ');
      await flush();
      expectIdentity(stale, original);
      expect(stale.root.textContent).toContain('Extracted text matches this saved version');
      expect(stale.root.textContent).toContain('Layout review incomplete');
      expect(stale.root.querySelector('pre')?.textContent).toBe(lastPassage);
      expect(staleService.check).toHaveBeenLastCalledWith(freshAction === 'retry'
        ? { kind: 'admission_winner', request: fresh } : { kind: 'saved_binding', binding });
      press(stale, 'check');
      await flush();
      expect(staleService.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: originalRequest });

      const coldService = service(confirmed(original));
      const cold = mount(competitor, coldService);
      await flush();
      expectIdentity(cold, original);
      expect(coldService.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(coldService.admit).not.toHaveBeenCalled();
      expect(coldService.savePosition).not.toHaveBeenCalled();
      expect(staleService.savePosition).not.toHaveBeenCalled();
      originalView.view.dispose();
      stale.view.dispose();
      cold.view.dispose();
    }
  });

  const lostRaceDirections = directions.flatMap(([origin, competitor]) =>
    (['start', 'retry'] as const).map(action => [action, origin, competitor] as const));

  it.each(lostRaceDirections)('recovers the winning %s from %s after the distinct reply to %s is lost', async (action, origin, competitor) => {
    const earlier = action === 'retry' ? priorAttempt() : null;
    const initial = earlier ? confirmed(earlier) : uninspected;
    const winning = request('winning-operation', earlier?.attemptId);
    const losing = request('losing-operation', earlier?.attemptId);
    const held = attempt(winning, attempts.winner);
    const launched = { ...held, stage: 'rendering' } as const;
    const pendingAdmission = deferred<AdmissionResult>();
    const effects = { operations: Number(!!earlier), attempts: Number(!!earlier),
      launches: Number(!!earlier), conversions: Number(!!earlier) };
    const winningService = service(initial);
    const losingService = service(initial);
    vi.mocked(winningService.admit).mockImplementationOnce(async submitted => {
      expect(submitted).toEqual(winning);
      effects.operations++;
      effects.attempts++;
      return pendingAdmission.promise;
    });
    vi.mocked(losingService.admit).mockRejectedValueOnce(new Error('Losing reply lost'));
    const winner = mount(origin, winningService, winning.operationId);
    const loser = mount(competitor, losingService, losing.operationId);
    await flush();
    operate(winner, action);
    operate(loser, action);
    await flush();
    expect(losingService.admit).toHaveBeenCalledExactlyOnceWith(losing);
    expect(document.activeElement).toBe(loser.control('check'));
    expect(loser.root.textContent).toContain(binding.fileVersionId);
    expect(loser.control('start')).toBeNull();
    expect(loser.control('retry')).toBeNull();

    const exact = { kind: 'original_operation', request: losing } as const;
    const winnerCheck = { kind: 'admission_winner', request: losing } as const;
    const absent = { outcome: 'operation_absent', request: losing } as const;
    const foreign = { ...losing, binding: { ...binding, fileVersionId: 'foreign-version' } };
    for (const inconclusive of [
      { outcome: 'unconfirmed', reason: 'inspection_state_unreadable' },
      { outcome: 'unconfirmed', reason: 'operation_unobserved' },
      { outcome: 'operation_absent', request: foreign },
      { outcome: 'pending', request: losing },
      confirmed(held),
    ] as AdmissionReadback[]) {
      vi.mocked(losingService.check).mockResolvedValueOnce(inconclusive);
      const before = vi.mocked(losingService.check).mock.calls.length;
      press(loser, 'check', ' ');
      await flush();
      expect(vi.mocked(losingService.check).mock.calls.slice(before)).toEqual([[exact]]);
      expect(loser.status()).toContain('Check this saved version');
      expect(loser.root.textContent).not.toContain(winning.operationId);
    }

    const unrelated = attempt(action === 'retry' ? request('unrelated-retry', 'different-predecessor')
      : { ...winning, binding: foreign.binding }, 'unrelated-attempt');
    vi.mocked(losingService.check).mockResolvedValueOnce(absent).mockResolvedValueOnce(confirmed(unrelated));
    const before = vi.mocked(losingService.check).mock.calls.length;
    press(loser, 'check');
    await flush();
    expect(vi.mocked(losingService.check).mock.calls.slice(before), 'positive absence permits recovery of the submitted intent’s winner')
      .toEqual([[exact], [winnerCheck]]);
    expect(loser.root.textContent).not.toContain(unrelated.attemptId);
    expect(loser.control('start')).toBeNull();
    expect(loser.control('retry')).toBeNull();
    vi.mocked(losingService.check).mockResolvedValueOnce(absent).mockResolvedValueOnce(confirmed(held));
    press(loser, 'check', ' ');
    await flush();
    expect(losingService.check).toHaveBeenLastCalledWith(winnerCheck);
    expectIdentity(loser, held);
    expect(loser.root.textContent).not.toContain(losing.operationId);
    expect(effects).toEqual({ operations: 1 + Number(!!earlier), attempts: 1 + Number(!!earlier),
      launches: Number(!!earlier), conversions: Number(!!earlier) });

    effects.launches++;
    effects.conversions++;
    pendingAdmission.resolve({ outcome: 'admitted', attempt: launched });
    await flush();
    vi.mocked(losingService.check).mockResolvedValue(confirmed(launched));
    press(loser, 'check');
    await flush();
    expect(losingService.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: winning });
    expectIdentity(loser, launched);
    const finished = readyAttempt(launched);
    vi.mocked(losingService.check).mockResolvedValue(confirmed(finished));
    press(loser, 'check', ' ');
    await flush();
    expectIdentity(loser, finished);
    expect(vi.mocked(losingService.readPage).mock.calls).toEqual(finished.pages!.pages.map(({ key: page }) =>
      [binding, { evidence: finished.pages!.key, page }]));
    expect(winningService.admit).toHaveBeenCalledExactlyOnceWith(winning);
    expect(losingService.admit).toHaveBeenCalledExactlyOnceWith(losing);
    expect(effects).toEqual({ operations: 1 + Number(!!earlier), attempts: 1 + Number(!!earlier),
      launches: 1 + Number(!!earlier), conversions: 1 + Number(!!earlier) });
    for (const boundary of [winningService, losingService]) {
      expect(boundary.savePosition).not.toHaveBeenCalled();
      expect(boundary.recordCheck).not.toHaveBeenCalled();
      expect(boundary.decide).not.toHaveBeenCalled();
    }
  });

  it.each(directions)('reconciles delayed Retry from %s to %s after the winning Retry itself becomes eligible', async (origin, competitor) => {
    for (const unavailable of [false, true]) {
      const earlier = priorAttempt();
      const winning = request('winning-retry', earlier.attemptId);
      const delayed = request('delayed-retry', earlier.attemptId);
      const admitted = attempt(winning, attempts.winner);
      const settled = failed(admitted, 'contained');
      const originService = service(confirmed(earlier));
      const staleService = service(confirmed(earlier));
      vi.mocked(originService.admit).mockResolvedValueOnce({ outcome: 'admitted', attempt: admitted });
      const originalView = mount(origin, originService, winning.operationId);
      const stale = mount(competitor, staleService, delayed.operationId, 'freshly-confirmed-retry');
      await flush();
      press(stale, 'retry');
      expect(stale.control('confirm-retry')?.textContent).toContain(earlier.attemptId);
      operate(originalView, 'retry');
      await flush();
      vi.mocked(originService.check).mockResolvedValue(confirmed(settled));
      press(originalView, 'check');
      await flush();
      expectIdentity(originalView, settled);
      expect(originalView.control('retry')).not.toBeNull();
      const reply = deferred<AdmissionResult>();
      vi.mocked(staleService.admit).mockReturnValueOnce(reply.promise);
      press(stale, 'confirm-retry');
      reply.resolve(unavailable
        ? { outcome: 'refused', reason: 'predecessor_unconfirmed' }
        : { outcome: 'superseded', attempt: settled });
      await flush();
      expect(staleService.admit).toHaveBeenCalledExactlyOnceWith(delayed);
      if (unavailable) {
        expect(document.activeElement).toBe(stale.control('check'));
        expect(stale.control('retry')).toBeNull();
        expect(stale.status()).toContain('winning Retry and its predecessor could not be verified');
        expect(stale.root.textContent).not.toContain(winning.operationId);
        vi.mocked(staleService.check).mockResolvedValueOnce({ outcome: 'unconfirmed', reason: 'predecessor_unconfirmed' });
        press(stale, 'check');
        await flush();
        expect(staleService.check).toHaveBeenLastCalledWith({ kind: 'admission_winner', request: delayed });
        expect(stale.control('retry')).toBeNull();
        vi.mocked(staleService.check).mockResolvedValue(confirmed(settled));
        press(stale, 'check', ' ');
        await flush();
        expect(staleService.check).toHaveBeenLastCalledWith({ kind: 'admission_winner', request: delayed });
      } else {
        expect(stale.status()).toContain('confirmed Retry predecessor was superseded');
      }
      expectIdentity(stale, settled);
      expect(stale.control('confirm-retry')).toBeNull();

      for (const entry of [origin, competitor]) {
        const coldService = service(confirmed(settled));
        const cold = mount(entry, coldService);
        await flush();
        expectIdentity(cold, settled);
        expect(coldService.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
        expect(coldService.admit).not.toHaveBeenCalled();
        expect(coldService.savePosition).not.toHaveBeenCalled();
        cold.view.dispose();
      }
      vi.mocked(originService.admit).mockResolvedValueOnce({ outcome: 'replay', attempt: settled });
      await originalView.view.submitAdmission(winning);
      expectIdentity(originalView, settled);
      expect(originService.admit).toHaveBeenLastCalledWith(winning);

      press(stale, 'retry');
      expect(stale.control('confirm-retry')?.textContent).toContain(settled.attemptId);
      expect(staleService.admit).toHaveBeenCalledTimes(1);
      const fresh = request('freshly-confirmed-retry', settled.attemptId);
      const successor = attempt(fresh, attempts.successor);
      vi.mocked(staleService.admit).mockResolvedValueOnce({ outcome: 'admitted', attempt: successor });
      press(stale, 'confirm-retry');
      await flush();
      expect(staleService.admit).toHaveBeenCalledTimes(2);
      expect(staleService.admit).toHaveBeenLastCalledWith(fresh);
      expectIdentity(stale, successor);
      press(originalView, 'check');
      await flush();
      expect(originService.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: winning });
      expectIdentity(originalView, settled);
      expect(staleService.savePosition).not.toHaveBeenCalled();
      originalView.view.dispose();
      stale.view.dispose();
    }
  });

  it.each([editor, history])('restores deliberate Start after a positively pristine Check following an initial outage in %s', async entry => {
    const supplied = service({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
    vi.mocked(supplied.check).mockResolvedValueOnce({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' })
      .mockResolvedValueOnce(uninspected);
    const original = request('deliberate-first-start');
    const view = mount(entry, supplied, original.operationId);
    await flush();
    expect(view.control('start')).toBeNull();
    expect(view.status()).toContain('could not be read');
    press(view, 'check', ' ');
    await flush();
    expect(supplied.check).toHaveBeenNthCalledWith(2, { kind: 'saved_binding', binding });
    expectPassive(supplied);
    expect(view.status()).toContain('Uninspected');
    vi.mocked(supplied.admit).mockResolvedValueOnce({ outcome: 'admitted', attempt: attempt(original, 'first-attempt') });
    operate(view, 'start');
    await flush();
    expect(supplied.admit).toHaveBeenCalledExactlyOnceWith(original);
    expectIdentity(view, attempt(original, 'first-attempt'));
    expectPassive(supplied, 1);
  });

  it.each(directions)('keeps definite Start and Retry refusals visible through unresolved Check from %s to %s', async (entry, reopened) => {
    for (const [viewEntry, action] of [[entry, 'start'], [reopened, 'retry']] as const) {
      const earlier = action === 'retry' ? priorAttempt() : null;
      const refused = request('definitely-refused-operation', earlier?.attemptId);
      const supplied = service(earlier ? confirmed(earlier) : uninspected);
      vi.mocked(supplied.admit).mockResolvedValueOnce({ outcome: 'refused', reason: 'evidence_unconfirmed' });
      const view = mount(viewEntry, supplied, refused.operationId);
      await flush();
      operate(view, action);
      await flush();
      expect(document.activeElement).toBe(view.control('check'));
      vi.mocked(supplied.check).mockResolvedValueOnce({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
      press(view, 'check', ' ');
      await flush();
      expect(view.status()).toContain('The original inspection could not be read.');
      expect(view.root.textContent).toContain(action === 'retry' ? 'Retry was refused.' : 'Start was refused.');
      expect(view.root.textContent).toContain('The exact evidence could not be verified.');
      expect(view.control('start')).toBeNull();
      expect(view.control('retry')).toBeNull();
      expectPassive(supplied, 1);
      view.view.dispose();
    }
  });

  it.each(directions)('restores a distinct deliberate Start after a positive Check of a definite refusal in %s and %s', async (entry, reopened) => {
    for (const viewEntry of [entry, reopened]) {
      const refused = request('refused-first-start');
      const deliberate = request('new-deliberate-start');
      const supplied = service();
      const tracked = { operations: 0, attempts: 0, launches: 0, conversions: 0 };
      vi.mocked(supplied.admit).mockResolvedValueOnce({ outcome: 'refused', reason: 'evidence_unconfirmed' })
        .mockImplementationOnce(async submitted => {
          expect(submitted).toEqual(deliberate);
          tracked.operations++;
          tracked.attempts++;
          tracked.launches++;
          tracked.conversions++;
          return { outcome: 'admitted', attempt: attempt(submitted, 'new-start-attempt') };
        });
      const view = mount(viewEntry, supplied, refused.operationId, deliberate.operationId);
      await flush();
      operate(view, 'start');
      await flush();
      expect(document.activeElement).toBe(view.control('check'));
      expect(view.control('start')).toBeNull();
      press(view, 'check', ' ');
      await flush();
      expect(supplied.check).toHaveBeenLastCalledWith({ kind: 'saved_binding', binding });
      expectPassive(supplied, 1);
      expect(tracked).toEqual({ operations: 0, attempts: 0, launches: 0, conversions: 0 });
      expect(view.status()).toContain('Start inspection is available.');
      expect(document.activeElement).toBe(view.control('start'));
      operate(view, 'start');
      await flush();
      expect(supplied.admit).toHaveBeenNthCalledWith(1, refused);
      expect(supplied.admit).toHaveBeenNthCalledWith(2, deliberate);
      expectIdentity(view, attempt(deliberate, 'new-start-attempt'));
      expect(tracked).toEqual({ operations: 1, attempts: 1, launches: 1, conversions: 1 });
      view.view.dispose();
    }
  });

  it.each(directions)('restores fresh Retry confirmation after the refused request’s exact eligible predecessor in %s and %s', async (entry, reopened) => {
    for (const viewEntry of [entry, reopened]) {
      const earlier = priorAttempt();
      const refused = request('refused-retry', earlier.attemptId);
      const deliberate = request('new-deliberate-retry', earlier.attemptId);
      const supplied = service(confirmed(earlier));
      const tracked = { operations: 1, attempts: 1, launches: 1, conversions: 1 };
      vi.mocked(supplied.admit).mockResolvedValueOnce({ outcome: 'refused', reason: 'evidence_unconfirmed' })
        .mockImplementationOnce(async submitted => {
          expect(submitted).toEqual(deliberate);
          tracked.operations++;
          tracked.attempts++;
          tracked.launches++;
          tracked.conversions++;
          return { outcome: 'admitted', attempt: attempt(submitted, 'new-retry-attempt') };
        });
      const view = mount(viewEntry, supplied, refused.operationId, deliberate.operationId);
      await flush();
      operate(view, 'retry');
      await flush();
      expect(document.activeElement).toBe(view.control('check'));
      expect(view.control('retry')).toBeNull();
      const proof: AdmissionReadback = { outcome: 'retry_predecessor_eligible', request: refused, attempt: earlier };
      vi.mocked(supplied.check).mockResolvedValueOnce(proof);
      press(view, 'check', ' ');
      await flush();
      expect(supplied.check).toHaveBeenLastCalledWith({ kind: 'admission_winner', request: refused });
      expectPassive(supplied, 1);
      expect(tracked).toEqual({ operations: 1, attempts: 1, launches: 1, conversions: 1 });
      expect(view.status()).toContain('Retry inspection is available.');
      expect(document.activeElement).toBe(view.control('retry'));
      press(view, 'retry');
      expect(document.activeElement).toBe(view.control('confirm-retry'));
      expect(view.control('confirm-retry')?.textContent).toContain(earlier.attemptId);
      expectPassive(supplied, 1);
      press(view, 'confirm-retry');
      await flush();
      expect(supplied.admit).toHaveBeenNthCalledWith(1, refused);
      expect(supplied.admit).toHaveBeenNthCalledWith(2, deliberate);
      expectIdentity(view, attempt(deliberate, 'new-retry-attempt'));
      expect(tracked).toEqual({ operations: 2, attempts: 2, launches: 2, conversions: 2 });
      view.view.dispose();
    }
  });

  it.each(directions)('reopens the retained definite refusal from %s in %s until that request resolves', async (entry, reopened) => {
    for (const action of ['start', 'retry'] as const) {
      const earlier = action === 'retry' ? priorAttempt() : null;
      const refused = request('retained-refused-operation', earlier?.attemptId);
      const result = { outcome: 'refused', reason: 'evidence_unconfirmed' } as const;
      const warmService = service(earlier ? confirmed(earlier) : uninspected);
      vi.mocked(warmService.admit).mockResolvedValueOnce(result);
      const warm = mount(entry, warmService, refused.operationId);
      await flush();
      operate(warm, action);
      await flush();
      const retained = { request: vi.mocked(warmService.admit).mock.calls[0][0], reason: result.reason };
      expect(retained.request).toEqual(refused);
      warm.view.dispose();

      const coldService = service({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
      const next = request('distinct-after-cold-refusal', earlier?.attemptId);
      const cold = mountWithAdmission(reopened, coldService, retained, next.operationId);
      await flush();
      const exact = earlier ? { kind: 'admission_winner', request: refused } : { kind: 'saved_binding', binding };
      const message = earlier ? 'Retry was refused.' : 'Start was refused.';
      expect(coldService.check).toHaveBeenCalledExactlyOnceWith(exact);
      expect(document.activeElement).toBe(cold.root.querySelector('h1'));
      expect(cold.status()).toContain(message);
      expect(cold.control(action)).toBeNull();

      const wrongProof: AdmissionReadback = earlier
        ? { outcome: 'retry_predecessor_eligible', request: request('other-refused-retry', earlier.attemptId), attempt: earlier }
        : confirmed({ ...attempt(request('other-version-operation'), attempts.winner),
          request: { ...request('other-version-operation'), binding: { ...binding, fileVersionId: 'other-version' } } });
      vi.mocked(coldService.check).mockResolvedValueOnce(wrongProof);
      press(cold, 'check', ' ');
      await flush();
      expect(cold.status()).toContain(message);
      expect(cold.control(action)).toBeNull();
      expect(document.activeElement).toBe(cold.control('check'));
      expectPassive(coldService);

      vi.mocked(coldService.check).mockResolvedValueOnce(earlier
        ? { outcome: 'retry_predecessor_eligible', request: refused, attempt: earlier } : uninspected);
      press(cold, 'check', ' ');
      await flush();
      expect(coldService.check).toHaveBeenLastCalledWith(exact);
      expect(cold.root.textContent).not.toContain(message);
      expect(document.activeElement).toBe(cold.control(action));
      expectPassive(coldService);
      vi.mocked(coldService.admit).mockResolvedValueOnce({ outcome: 'admitted', attempt: attempt(next, 'deliberate-attempt') });
      operate(cold, action);
      await flush();
      expect(coldService.admit).toHaveBeenCalledExactlyOnceWith(next);
      expectIdentity(cold, attempt(next, 'deliberate-attempt'));
      expectPassive(warmService, 1);
      expectPassive(coldService, 1);
      cold.view.dispose();
    }
  });

  it.each(directions)('allows only deliberate continuation of the exact unpublished Start from %s to %s', async (entry, reopened) => {
    const original = request('externally-reserved-start');
    const exact = { kind: 'original_operation', request: original };
    const unavailable = { outcome: 'unconfirmed', reason: 'inspection_state_unreadable' } as const;
    const tracked = { reservations: 0, operations: 0, attempts: 0, launches: 0, conversions: 0 };
    const supplied = service();
    vi.mocked(supplied.admit).mockImplementationOnce(async submitted => {
      expect(submitted).toEqual(original);
      tracked.reservations++;
      return { ...unavailable, request: submitted };
    });
    const warm = mount(entry, supplied, original.operationId);
    await flush();
    operate(warm, 'start');
    await flush();
    expect(document.activeElement).toBe(warm.control('check'));
    warm.view.dispose();

    const coldService = service(unavailable);
    const cold = mountWithAdmission(reopened, coldService, vi.mocked(supplied.admit).mock.calls[0][0]);
    await flush();
    expect(coldService.check).toHaveBeenCalledExactlyOnceWith(exact);
    expect(cold.control('continue-start')).toBeNull();
    expect(cold.control('start')).toBeNull();
    expect(cold.control('retry')).toBeNull();
    const wrong = reserved(request('unrelated-reservation'));
    vi.mocked(coldService.check).mockResolvedValueOnce(wrong);
    press(cold, 'check', ' ');
    await flush();
    expect(cold.control('continue-start')).toBeNull();
    const proof = reserved(original);
    vi.mocked(coldService.check).mockResolvedValueOnce(proof);
    press(cold, 'check', ' ');
    await flush();
    expect(coldService.check).toHaveBeenLastCalledWith(exact);
    expectPassive(coldService);
    expect(tracked).toEqual({ reservations: 1, operations: 0, attempts: 0, launches: 0, conversions: 0 });
    expect(cold.status()).toContain(original.operationId);
    expect(document.activeElement).toBe(cold.control('continue-start'));
    expect(cold.control('start')).toBeNull();
    expect(cold.control('retry')).toBeNull();
    await cold.view.submitAdmission(request('competing-start'));
    await cold.view.submitAdmission(request('competing-retry', 'unverified-predecessor'));
    expectPassive(coldService);
    vi.mocked(coldService.continueAdmission).mockImplementationOnce(async submitted => {
      expect(submitted).toEqual(proof.continuation);
      tracked.operations++;
      tracked.attempts++;
      tracked.launches++;
      tracked.conversions++;
      return { outcome: 'admitted', attempt: reservedAttempt(submitted) };
    });
    press(cold, 'continue-start');
    await flush();
    expectIdentity(cold, attempt(original, 'original-attempt'));
    expectPassive(supplied, 1);
    expectPassive(coldService, 0, 1);
    expect(tracked).toEqual({ reservations: 1, operations: 1, attempts: 1, launches: 1, conversions: 1 });
  });

  const delayedRecoveries = [editor, history].flatMap(entry =>
    (['start', 'retry', 'continue-start'] as const).flatMap(action =>
      (['before Check', 'during Check'] as const).map(loss => ({ entry, action, loss }))));

  it.each(delayedRecoveries)('keeps focus in inactive $entry on $action recovery with focus lost $loss', async ({ entry, action, loss }) => {
    const predecessor = priorAttempt();
    const original = request('original-operation', action === 'retry' ? predecessor.attemptId : undefined);
    const retained = action === 'continue-start' ? original : { request: original, reason: 'evidence_unconfirmed' as const };
    const boundary = service({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
    const view = mountWithAdmission(entry, boundary, retained);
    await flush();
    const pending = deferred<AdmissionReadback>();
    vi.mocked(boundary.check).mockReturnValueOnce(pending.promise);
    const proof: AdmissionReadback = action === 'start' ? uninspected : action === 'retry'
      ? { outcome: 'retry_predecessor_eligible', request: original, attempt: predecessor }
      : reserved(original);
    const active = vi.spyOn(document, 'hasFocus');
    let activeDocument = true;
    active.mockImplementation(() => activeDocument);
    if (loss === 'before Check') activeDocument = false;
    press(view, 'check', ' ');
    if (loss === 'during Check') {
      activeDocument = false;
      window.dispatchEvent(new Event('blur'));
    }
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    pending.resolve(proof);
    await flush();
    expect(view.control(action)?.disabled).toBe(false);
    expect(view.status()).toMatch(/available|Continue the original Start/);
    expectPassive(boundary);
    expect(focus).not.toHaveBeenCalled();
  });

  it.each([editor, history])('keeps the surviving Check during automatic cold reservation recovery in %s', async entry => {
    const original = request('retained-reservation');
    const pending = deferred<AdmissionReadback>();
    const boundary = service();
    vi.mocked(boundary.check).mockReturnValueOnce(pending.promise);
    const view = mountWithAdmission(entry, boundary, original);
    const check = view.control('check');
    check!.focus();
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    pending.resolve(reserved(original));
    await flush();
    expect(view.status()).toContain('Continue the original Start');
    expect(view.control('continue-start')?.disabled).toBe(false);
    expectPassive(boundary);
    expect(document.activeElement).toBe(check);
    expect(focus).not.toHaveBeenCalled();
  });

  it.each([editor, history])('keeps later keyboard focus after departing and returning to Check in %s', async entry => {
    const original = request('retained-reservation');
    const boundary = service({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
    const view = mountWithAdmission(entry, boundary, original);
    await flush();
    const pending = deferred<AdmissionReadback>();
    vi.mocked(boundary.check).mockReturnValueOnce(pending.promise);
    press(view, 'check');
    view.control('back')!.focus();
    const check = view.control('check');
    check!.focus();
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    pending.resolve(reserved(original));
    await flush();
    expect(view.status()).toContain('Continue the original Start');
    expectPassive(boundary);
    expect(document.activeElement).toBe(check);
    expect(focus).not.toHaveBeenCalled();
  });

  it.each([editor, history])('requires exact absence and the current predecessor before another deliberate Retry in %s', async entry => {
    const predecessor = priorAttempt();
    const disputed = request('disputed-retry', predecessor.attemptId);
    const deliberate = request('deliberate-retry', predecessor.attemptId);
    const boundary = service(confirmed(predecessor));
    vi.mocked(boundary.admit).mockRejectedValueOnce(new Error('Synthetic admission reply lost'));
    const view = mount(entry, boundary, disputed.operationId, deliberate.operationId);
    await flush();
    operate(view, 'retry');
    await flush();
    const proof = { outcome: 'retry_predecessor_eligible', request: disputed, attempt: predecessor } as const;
    vi.mocked(boundary.check).mockResolvedValueOnce(proof);
    press(view, 'check');
    await flush();
    expect(view.control('retry')).toBeNull();
    vi.mocked(boundary.check).mockResolvedValueOnce({ outcome: 'operation_absent', request: disputed })
      .mockResolvedValueOnce({ ...proof, attempt: { ...predecessor, attemptId: 'other-predecessor' } });
    press(view, 'check');
    await flush();
    expect(view.control('retry')).toBeNull();
    vi.mocked(boundary.check).mockResolvedValueOnce({ outcome: 'operation_absent', request: disputed })
      .mockResolvedValueOnce(proof);
    press(view, 'check');
    await flush();
    expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'admission_winner', request: disputed });
    expectPassive(boundary, 1);
    expect(view.status()).toContain('Retry inspection is available.');
    expect(document.activeElement).toBe(view.control('retry'));
    press(view, 'retry');
    expectPassive(boundary, 1);
    const successor = attempt(deliberate, 'new-attempt');
    vi.mocked(boundary.admit).mockResolvedValueOnce({ outcome: 'admitted', attempt: successor });
    press(view, 'confirm-retry');
    await flush();
    expect(boundary.admit).toHaveBeenLastCalledWith(deliberate);
    expectIdentity(view, successor);
    expectPassive(boundary, 2);
  });

  it.each([editor, history])('makes the announced Retry keyboard-operable during optional retained text read in %s', async entry => {
    const ended = priorAttempt();
    const evidence = readyAttempt(ended).textEvidence!;
    const predecessor = { ...ended, stage: 'text_compared' as const, textEvidence: evidence, textEvidenceCurrent: true };
    const original = request('refused-retry', predecessor.attemptId);
    const deliberate = request('deliberate-retry', predecessor.attemptId);
    const boundary = service({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
    const view = mountWithAdmission(entry, boundary, { request: original, reason: 'evidence_unconfirmed' }, deliberate.operationId);
    await flush();
    const text = deferred<Awaited<ReturnType<InspectionService['readText']>>>();
    vi.mocked(boundary.readText).mockReturnValueOnce(text.promise);
    vi.mocked(boundary.check).mockResolvedValueOnce({
      outcome: 'retry_predecessor_eligible', request: original, attempt: predecessor,
    });
    press(view, 'check');
    await flush();
    expect(boundary.readText).toHaveBeenCalledExactlyOnceWith(binding, evidence);
    expectPassive(boundary);
    expect(view.status()).toContain('Retry inspection is available.');
    expect(document.activeElement).toBe(view.control('retry'));
    press(view, 'retry', ' ');
    const successor = attempt(deliberate, 'new-attempt');
    vi.mocked(boundary.admit).mockResolvedValueOnce({ outcome: 'admitted', attempt: successor });
    press(view, 'confirm-retry');
    await flush();
    expectIdentity(view, successor);
    text.resolve({ evidence, orderedText: lastPassage });
    await flush();
    expect(view.root.textContent).not.toContain(lastPassage);
    expectIdentity(view, successor);
    expectPassive(boundary, 1);
  });

  it.each([editor, history])('distinguishes a definite Continue refusal from uncertainty and Checks the original Start in %s', async entry => {
    const original = request('reserved-operation');
    const proof = reserved(original);
    const unavailable = { outcome: 'unconfirmed', reason: 'inspection_state_unreadable' } as const;
    const boundary = service(proof);
    const view = mountWithAdmission(entry, boundary, original);
    await flush();
    vi.mocked(boundary.continueAdmission).mockResolvedValueOnce({ ...unavailable, request: original })
      .mockResolvedValueOnce({ outcome: 'refused', reason: 'inspection_state_unreadable' });
    press(view, 'continue-start');
    await flush();
    const uncertain = view.status();
    press(view, 'check');
    await flush();
    press(view, 'continue-start');
    await flush();
    expect(view.status()).not.toBe(uncertain);
    expect(view.status()).toContain('Continue original Start was refused.');
    expect(view.root.textContent).toContain('Continue original Start was refused.');
    expect(view.control('continue-start')).toBeNull();
    vi.mocked(boundary.check).mockResolvedValueOnce(unavailable);
    press(view, 'check');
    await flush();
    expect(view.status()).toContain('Continue original Start was refused.');
    expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_reservation', reservation: proof.continuation });
    expect(vi.mocked(boundary.continueAdmission).mock.calls).toEqual([[proof.continuation], [proof.continuation]]);
    expectPassive(boundary, 0, 2);
  });

  it.each([editor, history])('keeps focus when the document blurs during either disputed Retry read in %s', async entry => {
    for (const during of ['exact operation', 'current predecessor']) {
      const predecessor = priorAttempt();
      const original = request('disputed-retry', predecessor.attemptId);
      const boundary = service({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
      const view = mountWithAdmission(entry, boundary, original);
      await flush();
      const exact = deferred<AdmissionReadback>();
      const winner = deferred<AdmissionReadback>();
      vi.mocked(boundary.check).mockReturnValueOnce(exact.promise).mockReturnValueOnce(winner.promise);
      press(view, 'check', ' ');
      const check = view.control('check');
      const focus = vi.spyOn(HTMLElement.prototype, 'focus');
      const leaveAndReturn = () => {
        window.dispatchEvent(new Event('blur'));
        window.dispatchEvent(new Event('focus'));
      };
      if (during === 'exact operation') leaveAndReturn();
      exact.resolve({ outcome: 'operation_absent', request: original });
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'admission_winner', request: original });
      expect(view.control('retry')).toBeNull();
      if (during === 'current predecessor') leaveAndReturn();
      winner.resolve({ outcome: 'retry_predecessor_eligible', request: original, attempt: predecessor });
      await flush();
      expect(view.status()).toContain('Retry inspection is available.');
      expect(view.control('retry')?.disabled).toBe(false);
      expect(document.activeElement).toBe(check);
      expect(focus).not.toHaveBeenCalled();
      expectPassive(boundary);
      focus.mockRestore();
      view.view.dispose();
    }
  });

  it.each([editor, history])('uses the document that owns activation for the delayed handoff in %s', async entry => {
    const frame = document.createElement('iframe');
    document.body.append(frame);
    const owner = frame.contentDocument!;
    const original = request('reserved-operation');
    const boundary = service({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
    const view = mountIn(owner, entry, boundary, original);
    await flush();
    const outerFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const ownerFocus = vi.spyOn(owner, 'hasFocus').mockReturnValue(true);
    const proof = reserved(original);
    const first = deferred<AdmissionReadback>();
    vi.mocked(boundary.check).mockReturnValueOnce(first.promise);
    press(view, 'check', ' ');
    ownerFocus.mockReturnValue(false);
    owner.defaultView!.dispatchEvent(new Event('blur'));
    first.resolve(proof);
    await flush();
    expect(view.status()).toContain('Continue the original Start');
    expect(owner.activeElement).toBe(view.control('check'));
    const second = deferred<AdmissionReadback>();
    vi.mocked(boundary.check).mockReturnValueOnce(second.promise);
    ownerFocus.mockReturnValue(true);
    outerFocus.mockReturnValue(false);
    press(view, 'check');
    second.resolve(proof);
    await flush();
    expect(owner.activeElement).toBe(view.control('continue-start'));
    expectPassive(boundary);
  });

  it.each([editor, history])('announces delayed retained text through document blur and later keyboard movement in %s', async entry => {
    const ended = priorAttempt();
    const evidence = readyAttempt(ended).textEvidence!;
    const predecessor = { ...ended, stage: 'text_compared' as const, textEvidence: evidence, textEvidenceCurrent: true };
    const original = request('refused-retry', predecessor.attemptId);
    const boundary = service({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
    const text = deferred<Awaited<ReturnType<InspectionService['readText']>>>();
    vi.mocked(boundary.readText).mockReturnValueOnce(text.promise);
    const view = mountWithAdmission(entry, boundary, { request: original, reason: 'evidence_unconfirmed' });
    await flush();
    vi.mocked(boundary.check).mockResolvedValueOnce({
      outcome: 'retry_predecessor_eligible', request: original, attempt: predecessor,
    });
    press(view, 'check');
    await flush();
    expect(document.activeElement).toBe(view.control('retry'));
    const back = view.control('back');
    back!.focus();
    vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    window.dispatchEvent(new Event('blur'));
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    text.resolve({ evidence, orderedText: lastPassage });
    await flush();
    expect(view.root.querySelector('pre')?.textContent).toBe(lastPassage);
    expect(view.status()).toContain('Retry inspection is available.');
    expect(document.activeElement).toBe(back);
    expect(focus).not.toHaveBeenCalled();
    expectPassive(boundary);
  });

  it.each(directions)('keeps a held Retry attributable from %s to %s until its original continuation is operable', async (entry, reopened) => {
    const predecessor = priorAttempt();
    const original = request('reserved-retry', predecessor.attemptId);
    const warmService = service(confirmed(predecessor));
    vi.mocked(warmService.admit).mockResolvedValueOnce({
      outcome: 'unconfirmed', request: original, reason: 'inspection_state_unreadable',
    });
    const warm = mount(entry, warmService, original.operationId);
    await flush();
    operate(warm, 'retry');
    await flush();
    expectPassive(warmService, 1);
    const retained = vi.mocked(warmService.admit).mock.calls[0][0];
    warm.view.dispose();
    const proof = reserved(original, 'original-retry-attempt');
    const boundary = service({ outcome: 'reservation_held', reservation: proof.continuation,
      publicationFenced: false, reason: 'inspection_state_unreadable' });
    const cold = mountWithAdmission(reopened, boundary, retained);
    await flush();
    expect(cold.root.textContent).toContain(original.operationId);
    expect(cold.status()).toContain('Local admission is unconfirmed.');
    expect(cold.control('continue-retry')).toBeNull();
    expect(cold.control('start')).toBeNull();
    expect(cold.control('retry')).toBeNull();
    expectPassive(boundary);
    vi.mocked(boundary.check).mockResolvedValueOnce(proof);
    press(cold, 'check', ' ');
    await flush();
    expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_reservation', reservation: proof.continuation });
    expect(document.activeElement).toBe(cold.control('continue-retry'));
    expectPassive(boundary);
    const winner = reservedAttempt(proof.continuation);
    vi.mocked(boundary.continueAdmission).mockResolvedValueOnce({ outcome: 'admitted', attempt: winner });
    press(cold, 'continue-retry');
    await flush();
    expectIdentity(cold, winner);
    expect(boundary.continueAdmission).toHaveBeenCalledExactlyOnceWith(proof.continuation);
    expectPassive(boundary, 0, 1);
  });

  it.each(lostRaceDirections)('Checks the exact %s after an ambiguous publication reply from %s and on cold entry in %s', async (action, origin, reopened) => {
    const earlier = action === 'retry' ? priorAttempt() : null;
    const original = request('possibly-published-operation', earlier?.attemptId);
    const originalAttempt = attempt(original, 'published-attempt');
    const exact = { kind: 'original_operation', request: original };
    const unsettled = { outcome: 'unconfirmed', reason: 'inspection_state_unreadable' } as const;
    const possiblyPublished = { ...unsettled, request: original };
    const supplied = service(earlier ? confirmed(earlier) : uninspected);
    vi.mocked(supplied.admit).mockResolvedValueOnce(possiblyPublished);
    const warm = mount(origin, supplied, original.operationId);
    await flush();
    operate(warm, action);
    await flush();
    expect(supplied.admit).toHaveBeenCalledExactlyOnceWith(original);
    expect(warm.control('start')).toBeNull();
    expect(warm.control('retry')).toBeNull();
    expect(document.activeElement).toBe(warm.control('check'));

    vi.mocked(supplied.check).mockResolvedValueOnce(unsettled).mockResolvedValueOnce(confirmed(originalAttempt));
    press(warm, 'check', ' ');
    await flush();
    expect(warm.control('start')).toBeNull();
    expect(warm.control('retry')).toBeNull();
    press(warm, 'check');
    await flush();
    expect(vi.mocked(supplied.check).mock.calls.slice(1)).toEqual([[exact], [exact]]);
    expectIdentity(warm, originalAttempt);
    expectPassive(supplied, 1);

    const retained = vi.mocked(supplied.admit).mock.calls[0][0];
    warm.view.dispose();
    const coldService = service(unsettled);
    vi.mocked(coldService.check).mockResolvedValueOnce(unsettled).mockResolvedValueOnce(confirmed(originalAttempt));
    const cold = mountWithAdmission(reopened, coldService, retained);
    await flush();
    expect(cold.control('start')).toBeNull();
    expect(cold.control('retry')).toBeNull();
    press(cold, 'check', ' ');
    await flush();
    expect(vi.mocked(coldService.check).mock.calls).toEqual([[exact], [exact]]);
    expectIdentity(cold, originalAttempt);
    expectPassive(coldService);
  });

  it.each(directions)('keeps Start held for an actually dispatched unobserved operation when reopening %s in %s', async (origin, reopened) => {
    const original = request('dispatched-unobserved-start');
    const supplied = service();
    vi.mocked(supplied.admit).mockRejectedValueOnce(new Error('Synthetic admission reply lost'));
    const warm = mount(origin, supplied, original.operationId);
    await flush();
    operate(warm, 'start');
    await flush();
    vi.mocked(supplied.check).mockResolvedValueOnce({ outcome: 'unconfirmed', reason: 'operation_unobserved' });
    press(warm, 'check');
    await flush();
    expect(warm.control('start')).toBeNull();
    expect(supplied.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: original });
    expectPassive(supplied, 1);
    warm.view.dispose();
    const coldService = service(uninspected);
    vi.mocked(coldService.check).mockImplementation(async query => query.kind === 'original_operation'
      ? { outcome: 'unconfirmed', reason: 'operation_unobserved' } : uninspected);
    const cold = mountWithAdmission(reopened, coldService, vi.mocked(supplied.admit).mock.calls[0][0]);
    await flush();
    expect(cold.control('start')).toBeNull();
    expect(cold.control('check')).not.toBeNull();
    expect(coldService.check).toHaveBeenCalledExactlyOnceWith({ kind: 'original_operation', request: original });
    expectPassive(coldService);
  });

  it.each(directions)('holds both entry Checks from %s to %s until established inspection state is restored', async (origin, reopened) => {
    for (const cleanupUnknown of [false, true]) {
      const original = request('established-start');
      const active = attempt(original, 'established-attempt', 'rendering');
      const restored = cleanupUnknown ? failed(active, 'unknown') : active;
      const unavailable = { outcome: 'unconfirmed', reason: 'inspection_state_unreadable' } as const;
      const scopedService = service(unavailable);
      const exactService = service(unavailable);
      const scoped = mount(origin, scopedService);
      const exact = mountWithAdmission(reopened, exactService, original);
      await flush();
      expect(scopedService.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(exactService.check).toHaveBeenCalledExactlyOnceWith({ kind: 'original_operation', request: original });
      for (const view of [scoped, exact]) {
        expect(view.root.textContent).toContain(binding.fileVersionId);
        expect(view.control('start')).toBeNull();
        expect(view.control('retry')).toBeNull();
        expect(view.status()).toContain('The original inspection could not be read.');
      }

      for (const [view, boundary] of [[scoped, scopedService], [exact, exactService]] as const) {
        vi.mocked(boundary.check).mockResolvedValueOnce(confirmed(restored));
        press(view, 'check', ' ');
        await flush();
        expectIdentity(view, restored);
        expect(view.control('start')).toBeNull();
        expect(view.control('retry')).toBeNull();
        expectPassive(boundary);
        expect(boundary.readPage).not.toHaveBeenCalled();
        view.view.dispose();
      }
    }
  });

  it.each(directions)('recovers the historical winning Retry from %s and from cold %s after a later successor', async (origin, reopened) => {
    const earlier = priorAttempt();
    const losing = request('stale-retry-with-lost-reply', earlier.attemptId);
    const winning = request('first-retry-winner', earlier.attemptId);
    const admittedWinner = attempt(winning, attempts.winner);
    const winner: AttemptReadback = { ...failed(admittedWinner, 'exited'), stage: 'text_compared', retryEligible: false,
      textEvidence: readyAttempt(admittedWinner).textEvidence, textEvidenceCurrent: true };
    const latestRequest = request('second-retry-winner', winner.attemptId);
    const latest = failed(attempt(latestRequest, attempts.successor), 'contained');
    const exact = { kind: 'original_operation', request: losing };
    const recovery: AdmissionCheck = { kind: 'admission_winner', request: losing };
    const supplied = service(confirmed(earlier));
    vi.mocked(supplied.admit).mockRejectedValueOnce(new Error('Synthetic stale Retry reply lost'));
    const warm = mount(origin, supplied, losing.operationId);
    await flush();
    operate(warm, 'retry');
    await flush();
    const recover: InspectionService['check'] = async query => {
      if (query.kind === 'original_operation' && query.request.operationId === losing.operationId) {
        return { outcome: 'operation_absent', request: losing };
      }
      return confirmed(query.kind === recovery.kind ? winner : latest);
    };
    vi.mocked(supplied.check).mockImplementation(recover);
    press(warm, 'check', ' ');
    await flush();
    expect(vi.mocked(supplied.check).mock.calls.slice(1)).toEqual([[exact], [recovery]]);
    expectIdentity(warm, winner);
    expect(warm.root.querySelector('pre')?.textContent).toBe(lastPassage);
    expect(warm.root.textContent).not.toContain(latest.attemptId);
    expect(warm.control('retry')).toBeNull();
    expectPassive(supplied, 1);

    const coldService = service();
    vi.mocked(coldService.check).mockImplementation(recover);
    const cold = mountWithAdmission(reopened, coldService, vi.mocked(supplied.admit).mock.calls[0][0], 'new-deliberate-retry');
    await flush();
    expect(vi.mocked(coldService.check).mock.calls).toEqual([[exact], [recovery]]);
    expectIdentity(cold, winner);
    expect(cold.root.querySelector('pre')?.textContent).toBe(lastPassage);
    expect(cold.control('retry')).toBeNull();
    expectPassive(coldService);
    press(cold, 'check-current', ' ');
    await flush();
    expect(coldService.check).toHaveBeenLastCalledWith({ kind: 'saved_binding', binding });
    expectIdentity(cold, latest);
    expectPassive(coldService);
    press(cold, 'retry');
    expect(cold.control('confirm-retry')?.textContent).toContain(latest.attemptId);
    expectPassive(coldService);
    const next = request('new-deliberate-retry', latest.attemptId);
    vi.mocked(coldService.admit).mockResolvedValueOnce({ outcome: 'admitted', attempt: attempt(next, 'fresh-attempt') });
    press(cold, 'confirm-retry');
    await flush();
    expect(coldService.admit).toHaveBeenCalledExactlyOnceWith(next);
    expectPassive(coldService, 1);
  });

  it('refuses mismatched scope on passive Check and keeps the saved version visible', async () => {
    const foreign = { ...binding, opportunity: { ...binding.opportunity, context: { kind: 'campaign', campaignId: 'retained-context' } } } as const;
    const incoming = attempt({ ...request('foreign-operation'), binding: foreign }, 'foreign-attempt');
    const supplied = service(confirmed(incoming));
    const app = mount(history, supplied);
    await flush();
    expect(app.root.textContent).toContain(binding.fileVersionId);
    expect(app.root.textContent).not.toContain('foreign-attempt');
    expect(app.status()).toContain('could not be confirmed');
    expect(app.control('start')).toBeNull();
    expect(app.control('check')).not.toBeNull();
    expect(supplied.admit).not.toHaveBeenCalled();
  });
});

describe('saved CV page and decision review', () => {
  const concernReason = 'The page-one heading overlaps the first line.';
  const concernRecovery = 'Correct the heading in the editor.';

  function concernField(app: Mounted, field: 'reason' | 'recovery') {
    return app.root.querySelector<HTMLTextAreaElement>(`[data-inspection-control="concern-${field}"]`);
  }

  function typeConcern(app: Mounted) {
    press(app, 'incomplete', ' ');
    for (const [kind, text] of [['reason', concernReason], ['recovery', concernRecovery]] as const) {
      const field = concernField(app, kind)!;
      field.focus();
      field.value = text;
      field.dispatchEvent(new Event('input'));
    }
  }

  function committedDecision(value: AttemptReadback, request: DecisionRequest): Extract<DecisionReadback, { outcome: 'committed' }> {
    return { outcome: 'committed', decision: {
      request, pageCount: value.pages!.pages.length, reviewer, checks: value.checks,
      findings: request.disposition.kind === 'incomplete'
        ? [...value.findings, request.disposition.finding] : value.findings,
    } };
  }

  function otherPageDecision(value: AttemptReadback): DecisionRequest {
    const set = value.pages!;
    return { operationId: 'other-incomplete-review', binding, evidence: set.key,
      settlementRevision: value.settlementRevision,
      disposition: { kind: 'incomplete', finding: {
        id: 'other-page-concern', checkName: 'Review concern', state: 'problem',
        reason: 'The page-two footer is clipped.', recovery: 'Correct the footer in the editor.',
        expectedPassages: [], location: { kind: 'page', page: set.pages[1].key },
      } },
    };
  }

  function expectDecisionEffects(boundary: InspectionService, positions: number, decisions: number, decisionReads: number,
    reservations = positions) {
    expect(boundary.admit).toHaveBeenCalledTimes(0);
    expect(boundary.continueAdmission).toHaveBeenCalledTimes(0);
    expect(boundary.reservePosition).toHaveBeenCalledTimes(reservations);
    expect(boundary.savePosition).toHaveBeenCalledTimes(positions);
    expect(boundary.recordCheck).toHaveBeenCalledTimes(0);
    expect(boundary.decide).toHaveBeenCalledTimes(decisions);
    expect(boundary.checkDecision).toHaveBeenCalledTimes(decisionReads);
    expect(boundary.returnToEditor).toHaveBeenCalledTimes(0);
  }

  function threePageReview() {
    const value = readyAttempt();
    const original = value.pages!;
    const third = { ...original.pages[1], key: { ordinal: 3, imageDigest: hash('a'), textDigest: hash('b') } };
    const set = { ...original, pages: [...original.pages, third] };
    value.pages = set;
    value.checks = checked(set);
    const positions = set.pages.map(({ key: page }) => ({ page, evidence: set.key }));
    return { value, set, positions };
  }

  function continuityReview(count: number, entryOrdinal: number) {
    const { value, set } = threePageReview();
    for (let ordinal = 4; ordinal <= count; ordinal++) {
      const digest = ordinal.toString(16).padStart(64, '0');
      set.pages.push({ ...set.pages[2], key: { ordinal, imageDigest: digest, textDigest: digest } });
    }
    const positions = set.pages.map(({ key: page }) => ({ page, evidence: set.key }));
    value.position = positions[entryOrdinal - 1];
    value.checks = checked(set);
    const display = (ordinal: number, imageData = image): DisplayPage => ({
      ...set.pages[ordinal - 1], evidence: set.key, imageData,
      text: `Ordered inventory passage on page ${ordinal}.`,
    });
    return { value, set, positions, display };
  }

  it.each([editor, history].flatMap(entry => (['next', 'previous'] as const).flatMap(direction =>
    (['missing native reply', 'slow unavailability'] as const).map(fault => ({ entry, direction, fault })))))(
    'reaches a verified page across $fault with $direction from $entry within one foreground budget',
    async ({ entry, direction, fault }) => {
      vi.useFakeTimers();
      const reverse = direction === 'previous';
      const origin = reverse ? 4 : 1;
      const destination = reverse ? 1 : 4;
      const { value, positions, display } = continuityReview(4, origin);
      const boundary = service(confirmed(value));
      const missing = [deferred<DisplayPage | null>(), deferred<DisplayPage | null>()];
      let recovered = false;
      vi.mocked(boundary.readPage).mockImplementation(async (saved, position) => {
        expect(saved).toEqual(binding);
        const ordinal = position.page.ordinal;
        expect(position).toEqual(positions[ordinal - 1]);
        if (recovered || ordinal === 1 || ordinal === 4) return display(ordinal);
        if (fault === 'missing native reply') return missing[ordinal - 2].promise;
        const reply = deferred<DisplayPage | null>();
        setTimeout(() => reply.resolve(null), 4_999);
        return reply.promise;
      });
      vi.mocked(boundary.savePosition).mockImplementation(async (_, position, order) => {
        value.position = position;
        value.positionRevision = order.revision;
        return { outcome: 'saved', position, order };
      });
      const app = mount(entry, boundary);
      await flush();
      await vi.advanceTimersByTimeAsync(5_000);
      expect(app.root.querySelector('img')?.alt).toBe(`Saved CV page ${origin} of 4`);
      expectDecisionEffects(boundary, 0, 0, 0);
      expect(boundary.readPage).toHaveBeenCalledTimes(4);

      press(app, direction, ' ');
      expect(app.control(direction)?.getAttribute('aria-disabled')).toBe('true');
      press(app, direction, ' ');
      await vi.advanceTimersByTimeAsync(5_000);
      const reason = fault === 'missing native reply' ? 'evidence read did not return' : 'evidence is unavailable';
      const visibleMessages = [...app.root.querySelectorAll('p:not([role="status"])')].map(node => node.textContent);
      for (const ordinal of [2, 3]) {
        const message = `Page ${ordinal} ${reason}. Check the inspection to recover.`;
        expect.soft(app.status()).toContain(message);
        expect.soft(visibleMessages).toContain(message);
      }
      expect.soft(app.root.querySelector('img')?.alt).toBe(`Saved CV page ${destination} of 4`);
      expect.soft(app.root.querySelector('pre')?.textContent).toBe(display(destination).text);
      expect.soft(document.activeElement).toBe(app.control(reverse ? 'next' : 'previous'));
      expect.soft(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[destination - 1], positionOrder('page-inspection', 1));
      expect.soft(vi.mocked(boundary.readPage).mock.calls.slice(4)).toEqual((reverse ? [3, 2, 1] : [2, 3, 4])
        .map(ordinal => [binding, positions[ordinal - 1]]));
      expect(app.control('reviewed')).toBeNull();
      expect(app.root.textContent).toContain('Historical checks.');
      expect(boundary.recordCheck).not.toHaveBeenCalled();

      const settled = app.status();
      for (const [index, reply] of missing.entries()) reply.resolve(display(index + 2));
      await flush();
      expect(app.status()).toBe(settled);
      recovered = true;
      press(app, 'check', ' ');
      await flush();
      expect.soft(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect.soft(app.root.querySelector('img')?.alt).toBe(`Saved CV page ${destination} of 4`);
      expect.soft(app.control('reviewed')).not.toBeNull();
      expect(document.activeElement).toBe(app.control('check'));
      expect.soft(boundary.readPage).toHaveBeenCalledTimes(10);
      expect.soft(boundary.savePosition).toHaveBeenCalledOnce();
      expect(boundary.decide).not.toHaveBeenCalled();
      expect(boundary.admit).not.toHaveBeenCalled();
      expect(boundary.continueAdmission).not.toHaveBeenCalled();
    },
  );

  it.each([editor, history].flatMap(entry => ['immediate page', 'late ancillary reply', 'late resumed reply']
    .map(timing => ({ entry, timing }))))(
    'settles a 128-page cold scan in one budget with a $timing from $entry',
    async ({ entry, timing }) => {
      vi.useFakeTimers();
      const delayedResume = timing === 'late resumed reply';
      const { value, positions, display } = continuityReview(128, delayedResume ? 128 : 1);
      const boundary = service(confirmed(value));
      const lateOrdinal = timing === 'immediate page' ? null : delayedResume ? 128 : 2;
      const lateReply = deferred<DisplayPage | null>();
      const missing = deferred<DisplayPage | null>();
      const silent: HTMLImageElement[] = [];
      imageOutcomes.set(alternateImage, element => { silent.push(element); });
      vi.mocked(boundary.readPage).mockImplementation(async (saved, position) => {
        const ordinal = position.page.ordinal;
        expect(saved).toEqual(binding);
        expect(position).toEqual(positions[ordinal - 1]);
        if (ordinal === lateOrdinal) return lateReply.promise;
        if (ordinal === 127) return missing.promise;
        return display(ordinal, ordinal === 1 ? image : alternateImage);
      });
      const app = mount(entry, boundary);
      await flush();
      expect.soft(boundary.readPage).toHaveBeenCalledTimes(128);
      expect.soft(silent).toHaveLength(lateOrdinal ? 125 : 126);
      expect(app.root.querySelector('img')?.alt).toBe(delayedResume ? undefined : 'Saved CV page 1 of 128');
      await vi.advanceTimersByTimeAsync(4_999);
      if (lateOrdinal) lateReply.resolve(display(lateOrdinal, alternateImage));
      await flush();
      expect.soft(silent).toHaveLength(126);
      expect(app.control('reviewed')).toBeNull();
      await vi.advanceTimersByTimeAsync(1);
      expect.soft(app.root.querySelector('[role="progressbar"]')).toBeNull();
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 128');
      expect.soft(app.root.querySelector('pre')?.textContent).toBe(display(1).text);
      expect.soft(app.status()).toContain(`Page ${lateOrdinal ?? 2} image did not finish loading.`);
      expect.soft(app.status()).toContain('Page 127 evidence read did not return.');
      expect.soft(boundary.readPage).toHaveBeenCalledTimes(128);
      expect.soft(new Set(vi.mocked(boundary.readPage).mock.calls.map(([, position]) => position.page.ordinal)).size).toBe(128);
      expect(app.control('reviewed')).toBeNull();
      expect(document.activeElement).toBe(app.root.querySelector('h1'));
      const settled = app.status();
      for (const element of silent) completeImageLoad(element);
      missing.resolve(display(127));
      await flush();
      expect(app.status()).toBe(settled);
      expect(app.control('reviewed')).toBeNull();
      expect(boundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expectDecisionEffects(boundary, 0, 0, 0);
      if (timing === 'immediate page') {
        press(app, 'editor', ' ');
        await flush();
        expect(boundary.returnToEditor).toHaveBeenCalledExactlyOnceWith(binding.opportunity);
        expect(app.status()).toContain('The original opportunity is unavailable in the editor.');
        expect(document.activeElement).toBe(app.control('editor'));
        const visible = [...app.root.querySelectorAll('p:not([role="status"])')].map(node => node.textContent);
        expect(visible).toContain('Page 2 image did not finish loading. Check the inspection to recover.');
        expect(visible).toContain('Page 127 evidence read did not return. Check the inspection to recover.');
        expect(app.control('reviewed')).toBeNull();
      }
    },
  );

  it.each([editor, history])(
    'preserves current zoom, both pan offsets, ordered selection and keyboard focus at ancillary settlement from %s',
    async entry => {
      const { value, positions, display } = continuityReview(3, 1);
      const boundary = service(confirmed(value));
      const later = deferred<DisplayPage | null>();
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) =>
        position.page.ordinal === 3 ? later.promise : display(position.page.ordinal));
      const app = mount(entry, boundary);
      await flush();
      press(app, 'zoom-in', ' ');
      press(app, 'pan-right', ' ');
      press(app, 'pan-down', ' ');
      // jsdom stores scroll offsets and ranges. It has no page layout or image decoder.
      const viewport = app.root.querySelector<HTMLElement>('[aria-label="Page image"]')!;
      const text = app.root.querySelector('pre')!;
      const selection = document.getSelection()!;
      selection.setBaseAndExtent(text.firstChild!, 8, text.firstChild!, 17);
      expect(selection.toString()).toBe('inventory');
      expect([viewport.scrollLeft, viewport.scrollTop]).toEqual([100, 100]);
      expect(app.root.querySelector('img')?.style.width).toBe('125%');
      expect(app.control('reviewed')).toBeNull();
      later.resolve(display(3));
      await flush();
      const current = app.root.querySelector<HTMLElement>('[aria-label="Page image"]')!;
      expect.soft([current.scrollLeft, current.scrollTop]).toEqual([100, 100]);
      expect.soft(current.querySelector('img')?.style.width).toBe('125%');
      expect.soft(current.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
      expect.soft(app.root.querySelector('pre')).toBe(text);
      expect.soft(selection.anchorNode).toBe(text.firstChild);
      expect.soft(selection.anchorOffset).toBe(8);
      expect.soft(selection.focusOffset).toBe(17);
      expect.soft(selection.toString()).toBe('inventory');
      expect(document.activeElement).toBe(app.control('pan-down'));
      expect(app.root.querySelector('[role="progressbar"]')).toBeNull();
      expect(app.control('reviewed')).not.toBeNull();
      expect(vi.mocked(boundary.readPage).mock.calls).toEqual(positions.map(position => [binding, position]));
      expectDecisionEffects(boundary, 0, 0, 0);
    },
  );

  it.each([editor, history])(
    'blocks duplicate exact passive decision Check during an unresolved reviewed write from %s',
    async entry => {
      const { value, positions, display } = continuityReview(3, 1);
      const boundary = service(confirmed(value));
      const write = deferred<DecisionReadback>();
      const read = deferred<DecisionReadback>();
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
      vi.mocked(boundary.decide).mockReturnValueOnce(write.promise);
      vi.mocked(boundary.checkDecision).mockReturnValueOnce(read.promise);
      const app = mount(entry, boundary, 'deliberate-reviewed');
      await flush();
      press(app, 'reviewed', ' ');
      const original: DecisionRequest = { operationId: 'deliberate-reviewed', binding,
        evidence: positions[0].evidence, settlementRevision: value.settlementRevision, disposition: { kind: 'reviewed' } };
      expect(boundary.decide).toHaveBeenCalledExactlyOnceWith(original);
      expect(app.control('check-decision')?.getAttribute('aria-disabled')).toBeNull();
      press(app, 'check-decision', ' ');
      expect.soft(app.control('check-decision')?.getAttribute('aria-disabled')).toBe('true');
      expect(app.status()).toContain('Checking the review decision');
      press(app, 'check-decision');
      expect.soft(boundary.checkDecision).toHaveBeenCalledExactlyOnceWith(original);
      expect(document.activeElement).toBe(app.control('check-decision'));
      const committed = committedDecision(value, original);
      read.resolve(committed);
      await flush();
      expect.soft(app.control('check-decision')).toBeNull();
      expect.soft(document.activeElement).toBe(app.control('check'));
      expect.soft(app.status()).toContain('reviewed all 3 actual pages');
      const settled = app.status();
      write.resolve({ outcome: 'unconfirmed', reason: 'operation_unobserved' });
      await flush();
      expect(app.status()).toBe(settled);
      expect.soft(app.control('reviewed')).toBeNull();
      expect.soft(boundary.checkDecision).toHaveBeenCalledTimes(1);
      expect(boundary.readPage).toHaveBeenCalledTimes(3);
      expect(boundary.recordCheck).not.toHaveBeenCalled();
      expect(boundary.savePosition).not.toHaveBeenCalled();
    },
  );

  it.each(directions)(
    'cold reopen keeps the last intended page after reverse position-write completion from %s to %s',
    async (entry, reopened) => {
      const { value, positions, display } = continuityReview(3, 1);
      value.positionRevision = 7;
      const boundary = service(confirmed(structuredClone(value)));
      const release = [deferred<void>(), deferred<void>()];
      const commits: ResumePosition[] = [];
      const returns: PositionWrite[] = [];
      vi.mocked(boundary.check).mockResolvedValue(confirmed(structuredClone(value)));
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
      vi.mocked(boundary.savePosition).mockImplementation(async (saved, position, order) => {
        expect(saved).toEqual(binding);
        expect(order.operationId).toBe(value.request.operationId);
        await release[position.page.ordinal - 2].promise;
        const result: PositionWrite = order.revision > value.positionRevision
          ? { outcome: 'saved', position, order } : { outcome: 'refused', reason: 'revision_changed' };
        if (result.outcome === 'saved') {
          commits.push(position);
          value.position = position;
          value.positionRevision = order.revision;
        }
        returns.push(result);
        return result;
      });
      const app = mount(entry, boundary);
      await flush();
      press(app, 'next', ' ');
      await flush();
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      expect(boundary.savePosition).toHaveBeenCalledTimes(1);
      press(app, 'next', ' ');
      await flush();
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect(document.activeElement).toBe(app.control('previous'));
      expect(vi.mocked(boundary.savePosition).mock.calls).toEqual([
        [binding, positions[1], positionOrder(value.request.operationId, 8)],
        [binding, positions[2], positionOrder(value.request.operationId, 9)],
      ]);
      release[1].resolve();
      await flush();
      expect(value.position).toEqual(positions[2]);
      press(app, 'zoom-in', ' ');
      press(app, 'pan-down', ' ');
      const viewport = app.root.querySelector<HTMLElement>('[aria-label="Page image"]')!;
      const before = app.status();
      release[0].resolve();
      await flush();
      expect(value.position).toEqual(positions[2]);
      expect(value.positionRevision).toBe(9);
      expect(commits).toEqual([positions[2]]);
      expect(returns).toEqual([
        { outcome: 'saved', position: positions[2], order: positionOrder(value.request.operationId, 9) },
        { outcome: 'refused', reason: 'revision_changed' },
      ]);
      expect(app.status()).toBe(before);
      expect(document.activeElement).toBe(app.control('pan-down'));
      expect(viewport.querySelector('img')?.style.width).toBe('125%');
      expect(viewport.scrollTop).toBe(100);
      expectDecisionEffects(boundary, 2, 0, 0);
      expect(boundary.readPage).toHaveBeenCalledTimes(5);

      press(app, 'back');
      const coldBoundary = service(confirmed(structuredClone(value)));
      vi.mocked(coldBoundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
      const cold = mount(reopened, coldBoundary);
      await flush();
      expectIdentity(cold, value);
      expect.soft(coldBoundary.readPage).toHaveBeenNthCalledWith(1, binding, positions[2]);
      expect.soft(cold.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect.soft(cold.root.querySelector('pre')?.textContent).toBe(display(3).text);
      expect(document.activeElement).toBe(cold.root.querySelector('h1'));
      expectDecisionEffects(coldBoundary, 0, 0, 0);
    },
  );

  it.each([editor, history].flatMap(entry => (['identical', 'different page', 'different evidence',
    'different image', 'different text', 'newer visible position', 'confirmed newer visible position',
    'newer durable position'] as const).map(change => ({ entry, change }))))(
    'passive Check preserves only the exact qualified reading position from $entry ($change)',
    async ({ entry, change }) => {
      const { value, set, positions, display } = continuityReview(3, 1);
      const boundary = service(confirmed(structuredClone(value)));
      const writing = deferred<PositionWrite>();
      vi.mocked(boundary.savePosition).mockReturnValue(writing.promise);
      let changed = false;
      const revised = structuredClone(value);
      if (change === 'different page' || change === 'newer durable position') {
        revised.position = positions[2];
        revised.positionRevision = 2;
      } else if (change === 'different evidence') {
        const key = { ...set.key, pageSetDigest: hash('9') };
        revised.pages = { ...set, key };
        revised.position = { ...positions[0], evidence: key };
      }
      imageOutcomes.set(alternateImage, element => completeImageLoad(element));
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => {
        const result = { ...display(position.page.ordinal), evidence: position.evidence };
        if (!changed) return result;
        if (change === 'different image') result.imageData = alternateImage;
        if (change === 'different text') result.text += ' Revised transcription.';
        return result;
      });
      const app = mount(entry, boundary);
      await flush();
      const deliberate = change === 'newer visible position' || change === 'confirmed newer visible position'
        || change === 'newer durable position';
      const settle = () => {
        const [, position, order] = vi.mocked(boundary.savePosition).mock.calls[0];
        writing.resolve({ outcome: 'saved', position, order });
      };
      if (deliberate) {
        press(app, 'next', ' ');
        await flush();
        expect(boundary.savePosition).toHaveBeenCalledTimes(1);
        expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
        if (change === 'confirmed newer visible position') {
          settle();
          await flush();
        }
      }
      press(app, 'zoom-in', ' ');
      press(app, 'pan-right', ' ');
      press(app, 'pan-down', ' ');
      const viewport = app.root.querySelector<HTMLElement>('[aria-label="Page image"]')!;
      const text = app.root.querySelector('pre')!.firstChild!;
      const selection = document.getSelection()!;
      app.control('check')!.focus();
      // jsdom stores offsets and ranges. It does not lay out or paint page images.
      selection.setBaseAndExtent(text, 7, text, 0);
      expect(selection.toString()).toBe('Ordered');
      expect([viewport.scrollLeft, viewport.scrollTop]).toEqual([100, 100]);
      const readsBeforeCheck = vi.mocked(boundary.readPage).mock.calls.length;
      changed = true;
      vi.mocked(boundary.check).mockResolvedValue(confirmed(structuredClone(revised)));
      press(app, 'check', ' ');
      await flush();
      const after = app.root.querySelector<HTMLElement>('[aria-label="Page image"]')!;
      const preserve = (deliberate && change !== 'newer durable position') || change === 'identical';
      const ordinal = revised.position?.page.ordinal === 3 ? 3 : deliberate ? 2 : 1;
      const read = { page: positions[ordinal - 1].page, evidence: revised.pages!.key };
      expect.soft(boundary.readPage).toHaveBeenNthCalledWith(readsBeforeCheck + 1, binding, read);
      expect.soft(after.querySelector('img')?.alt).toBe(`Saved CV page ${ordinal} of 3`);
      expect.soft(after.querySelector('img')?.style.width).toBe(preserve ? '125%' : '100%');
      expect.soft(after.querySelector('img')?.getAttribute('src')).toBe(change === 'different image' ? alternateImage : image);
      expect.soft(app.root.querySelector('pre')?.textContent).toBe(display(ordinal).text
        + (change === 'different text' ? ' Revised transcription.' : ''));
      expect.soft(document.activeElement).toBe(app.control('check'));
      expect.soft([after.scrollLeft, after.scrollTop]).toEqual(preserve ? [100, 100] : [0, 0]);
      expect.soft(selection.toString()).toBe(preserve ? 'Ordered' : '');
      if (preserve) {
        expect.soft(after).toBe(viewport);
        expect.soft(selection.anchorNode).toBe(text);
        expect.soft(selection.anchorOffset).toBe(7);
        expect.soft(selection.focusOffset).toBe(0);
      }
      if (deliberate) {
        if (change === 'newer durable position') writing.resolve({ outcome: 'refused', reason: 'revision_changed' });
        else if (change === 'newer visible position') settle();
        await flush();
        expect.soft(app.root.querySelector('img')?.alt).toBe(`Saved CV page ${ordinal} of 3`);
        expect.soft(document.activeElement).toBe(app.control('check'));
        expect.soft(app.status()).not.toContain('The last viewed page position could not be confirmed.');
      }
      expectDecisionEffects(boundary, deliberate ? 1 : 0, 0, 0);
    },
  );

  it.each([editor, history].flatMap(entry => [false, true].map(silent => ({ entry, silent }))))(
    'reuses the unresolved read-ahead on successive Next presses from $entry (silent image: $silent)',
    async ({ entry, silent }) => {
    vi.useFakeTimers();
    const { value, positions, display } = continuityReview(3, 1);
    const boundary = service(confirmed(value));
    const adjacent = deferred<DisplayPage | null>();
    const ahead = deferred<DisplayPage | null>();
    let pendingImage: HTMLImageElement | undefined;
    imageOutcomes.set(alternateImage, element => { pendingImage = element; });
    vi.mocked(boundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
    const app = mount(entry, boundary);
    await flush();
    vi.mocked(boundary.readPage).mockClear();
    vi.mocked(boundary.readPage).mockImplementation(async (_, position) =>
      position.page.ordinal === 2 ? adjacent.promise : ahead.promise);
    press(app, 'next', ' ');
    await vi.advanceTimersByTimeAsync(1);
    expect(vi.mocked(boundary.readPage).mock.calls).toEqual([[binding, positions[1]], [binding, positions[2]]]);
    adjacent.resolve(display(2));
    await flush();
    expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
    press(app, 'next', ' ');
    await flush();
    expect.soft(vi.mocked(boundary.readPage).mock.calls).toEqual([[binding, positions[1]], [binding, positions[2]]]);
    if (silent) await vi.advanceTimersByTimeAsync(4_999);
    ahead.resolve(display(3, silent ? alternateImage : image));
    await flush();
    if (silent) {
      expect(pendingImage).toBeDefined();
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      await vi.advanceTimersByTimeAsync(1);
      expect(app.status()).toContain('Page 3 image did not finish loading.');
      expect(app.root.querySelector('pre')?.textContent).toBe(display(3).text);
      const status = app.status();
      completeImageLoad(pendingImage!);
      await flush();
      expect(app.status()).toBe(status);
      expect(app.root.querySelector('img')).toBeNull();
      expectDecisionEffects(boundary, 1, 0, 0);
      return;
    }
    expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
    expect(document.activeElement).toBe(app.control('previous'));
    expectDecisionEffects(boundary, 2, 0, 0);
  });

  it.each(directions)(
    'measures a 60-second outstanding passive Check after Next is visible and the person returns from %s to %s',
    async (entry, reopened) => {
      vi.useFakeTimers();
      const { value, positions, display } = continuityReview(3, 1);
      value.positionRevision = 1;
      const durable = structuredClone(value);
      const boundary = service(confirmed(structuredClone(value)));
      vi.mocked(boundary.savePosition).mockImplementation(async (_, position, order) => {
        durable.position = position;
        durable.positionRevision = order.revision;
        return { outcome: 'saved', position, order };
      });
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
      const app = mount(entry, boundary);
      await flush();

      const page = deferred<DisplayPage | null>();
      const checking = deferred<AdmissionReadback>();
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) =>
        position.page.ordinal === 2 ? page.promise : display(position.page.ordinal));
      vi.mocked(boundary.check).mockReturnValueOnce(checking.promise);
      press(app, 'next', ' ');
      await flush();
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      page.resolve(display(2));
      await flush();
      const atVisible = app.root.querySelector('img')?.alt;
      expect(atVisible).toBe('Saved CV page 2 of 3');

      await vi.advanceTimersByTimeAsync(60_000);
      await flush();
      const atMinute = app.root.querySelector('img')?.alt;
      const status = app.status();
      const beforeBack = {
        reservations: vi.mocked(boundary.reservePosition).mock.calls.length,
        writes: vi.mocked(boundary.savePosition).mock.calls.length,
        durable: durable.position?.page.ordinal,
        revision: durable.positionRevision,
        backEnabled: app.control('back')?.disabled === false,
      };
      if (beforeBack.backEnabled) press(app, 'back', ' ');
      expect(app.back).toHaveBeenCalledTimes(1);
      app.view.dispose();
      expect.soft(durable.position).toEqual(positions[1]);
      expect.soft(durable.positionRevision).toBe(2);
      expect.soft(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[1], positionOrder(value.request.operationId, 2));

      const cold = service(confirmed(structuredClone(durable)));
      vi.mocked(cold.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
      const next = mount(reopened, cold);
      await flush();
      const atReopen = next.root.querySelector('img')?.alt;
      checking.resolve(confirmed(structuredClone(value)));
      await flush();
      const afterLate = {
        reservations: vi.mocked(boundary.reservePosition).mock.calls.length,
        writes: vi.mocked(boundary.savePosition).mock.calls.length,
        durable: durable.position?.page.ordinal,
        revision: durable.positionRevision,
        coldImage: next.root.querySelector('img')?.alt,
      };
      expect.soft(status).toContain('Reading saved inspection');
      expect.soft(atMinute).toBe('Saved CV page 2 of 3');
      expect.soft(beforeBack).toEqual({ reservations: 1, writes: 1, durable: 2, revision: 2, backEnabled: true });
      expect.soft(atReopen).toBe('Saved CV page 2 of 3');
      expect.soft(afterLate).toEqual({ reservations: 1, writes: 1, durable: 2, revision: 2, coldImage: atReopen });
      expect.soft(boundary.reservePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[1], value.request.operationId, 1, expect.objectContaining({ id: expect.any(String) }));
      expectDecisionEffects(cold, 0, 0, 0);
      expectDecisionEffects(boundary, 1, 0, 0);
    },
  );

  it.each(directions.flatMap(([entry, reopened]) => (['refused', 'unconfirmed before publication',
    'unconfirmed after publication'] as const).map(result => ({ entry, reopened, result }))))(
    'reports a $result position while Check stays silent in $entry and reopens the durable page in $reopened',
    async ({ entry, reopened, result }) => {
      vi.useFakeTimers();
      const { value, positions, display } = continuityReview(3, 1);
      value.positionRevision = 1;
      const durable = structuredClone(value);
      const page = deferred<DisplayPage | null>();
      const checking = deferred<AdmissionReadback>();
      const write = deferred<void>();
      const boundary = service(confirmed(structuredClone(value)));
      const read: InspectionService['readPage'] = async (_, position) => display(position.page.ordinal);
      vi.mocked(boundary.readPage).mockImplementation(read);
      vi.mocked(boundary.savePosition).mockImplementation(async (_, position, order) => {
        await write.promise;
        if (result === 'refused') return { outcome: 'refused', reason: 'evidence_unconfirmed' };
        if (result === 'unconfirmed after publication') {
          durable.position = position;
          durable.positionRevision = order.revision;
        }
        return { outcome: 'unconfirmed', reason: 'inspection_state_unreadable' };
      });
      const app = mount(entry, boundary);
      await flush();
      vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
      vi.mocked(boundary.check).mockReturnValueOnce(checking.promise);
      press(app, 'next', ' ');
      await flush();
      press(app, 'check', ' ');
      page.resolve(display(2));
      await flush();
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[1], positionOrder(value.request.operationId, 2));
      write.resolve();
      await vi.advanceTimersByTimeAsync(60_000);
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      expect(app.status()).toContain('Reading saved inspection');
      expect(app.status()).toContain('The last viewed page position could not be confirmed.');
      expect(app.root.textContent).toContain('The last viewed page position could not be confirmed.');
      expect(document.activeElement).toBe(app.control('check'));

      const ordinal = result === 'unconfirmed after publication' ? 2 : 1;
      expect(durable.positionRevision).toBe(ordinal);
      expect(durable.position).toEqual(positions[ordinal - 1]);
      press(app, 'back', ' ');
      expect(app.back).toHaveBeenCalledTimes(1);
      const cold = service(confirmed(structuredClone(durable)));
      vi.mocked(cold.readPage).mockImplementation(read);
      const next = mount(reopened, cold);
      await flush();
      expect(cold.readPage).toHaveBeenNthCalledWith(1, binding, positions[ordinal - 1]);
      expect(next.root.querySelector('img')?.alt).toBe(`Saved CV page ${ordinal} of 3`);
      expect(next.status()).not.toContain('The last viewed page position could not be confirmed.');
      checking.resolve(confirmed(structuredClone(value)));
      await flush();
      expect(next.root.querySelector('img')?.alt).toBe(`Saved CV page ${ordinal} of 3`);
      expect(durable.positionRevision).toBe(ordinal);
      expectDecisionEffects(boundary, 1, 0, 0);
      expectDecisionEffects(cold, 0, 0, 0);
    },
  );

  it.each([editor, history].flatMap(entry => ['same evidence', 'changed evidence', 'newer position'].flatMap(change =>
    ['page first', 'Check first'].map(first => ({ entry, first, change })))))(
    'settles overlapping deliberate Next and passive Check from $entry ($first, $change)',
    async ({ entry, first, change }) => {
      const { value, set, positions, display } = continuityReview(3, 1);
      value.positionRevision = 1;
      const durable = structuredClone(value);
      const page = deferred<DisplayPage | null>();
      const readback = deferred<AdmissionReadback>();
      const releaseReservation = deferred<void>();
      const boundary = service(confirmed(structuredClone(value)));
      const reserve = vi.mocked(boundary.reservePosition).getMockImplementation()!;
      const publish: InspectionService['savePosition'] = async (_, position, order) => {
        if (position.evidence.pageSetDigest !== durable.pages!.key.pageSetDigest) {
          return { outcome: 'refused', reason: 'evidence_unconfirmed' };
        }
        if (order.revision <= durable.positionRevision) return { outcome: 'refused', reason: 'revision_changed' };
        durable.position = position;
        durable.positionRevision = order.revision;
        return { outcome: 'saved', position, order };
      };
      const read: InspectionService['readPage'] = async (_, target) => {
        const currentSet = durable.pages!;
        if (target.evidence.pageSetDigest !== currentSet.key.pageSetDigest) return null;
        const currentPage = currentSet.pages[target.page.ordinal - 1];
        const original = display(target.page.ordinal);
        return { ...original, ...currentPage, evidence: currentSet.key,
          imageData: currentPage.key.imageDigest === original.key.imageDigest ? image : alternateImage };
      };
      vi.mocked(boundary.readPage).mockImplementation(read);
      vi.mocked(boundary.savePosition).mockImplementation(publish);
      const app = mount(entry, boundary);
      await flush();
      expect(boundary.readPage).toHaveBeenCalledTimes(3);
      vi.mocked(boundary.readPage).mockImplementationOnce(() => page.promise);
      vi.mocked(boundary.check).mockReturnValueOnce(readback.promise);
      press(app, 'next', ' ');
      await flush();
      expect(boundary.readPage).toHaveBeenNthCalledWith(4, binding, positions[1]);
      press(app, 'check', ' ');
      expect(app.status()).toContain('Reading saved inspection');
      expect(boundary.check).toHaveBeenNthCalledWith(2, { kind: 'original_operation', request: value.request });
      if (first === 'page first') {
        if (change !== 'same evidence') {
          vi.mocked(boundary.reservePosition).mockImplementationOnce(async (...args) => {
            const reply = await reserve(...args);
            await releaseReservation.promise;
            return reply;
          });
        }
        page.resolve(display(2));
        await flush();
        expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
        expect(app.status()).toContain('Reading saved inspection');
        expect.soft(boundary.reservePosition).toHaveBeenCalledTimes(1);
        expect(durable.positionRevision).toBe(change === 'same evidence' ? 2 : 1);
      }
      if (change === 'changed evidence') {
        const key = { ...set.key, pageSetDigest: hash('c') };
        const firstPage = { ...set.pages[0], key: { ...set.pages[0].key, imageDigest: hash('d') } };
        durable.pages = { ...set, key, pages: [firstPage, ...set.pages.slice(1)] };
        durable.position = { page: firstPage.key, evidence: key };
        durable.checks = checked(durable.pages);
        imageOutcomes.set(alternateImage, element => completeImageLoad(element));
      } else if (change === 'newer position') {
        const authoritative = await reserve(binding, positions[2], value.request.operationId, first === 'page first' ? 2 : 1, { id: 'independent-visit' });
        expect(authoritative.outcome).toBe('reserved');
        if (authoritative.outcome !== 'reserved') throw new Error('Expected the other entry to reserve a newer position');
        expect(await publish(binding, positions[2], authoritative.order)).toEqual({
          outcome: 'saved', position: positions[2], order: authoritative.order,
        });
      }
      readback.resolve(confirmed(structuredClone(change === 'same evidence' ? value : durable)));
      await flush();
      releaseReservation.resolve();
      await flush();
      if (first !== 'page first') {
        if (change === 'same evidence') {
          expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
          expect(app.status()).toContain('Inspection confirmed');
        }
        page.resolve(display(2));
        await flush();
      }
      const ordinal = change === 'changed evidence' ? 1 : change === 'newer position' ? 3 : 2;
      expect.soft(app.root.querySelector('img')?.alt).toBe(`Saved CV page ${ordinal} of 3`);
      expect.soft(app.status()).toContain(`Page ${ordinal} of 3`);
      if (change === 'changed evidence') {
        expect.soft(app.status()).toContain('Page navigation was canceled because the inspection evidence changed.');
        expect.soft(app.root.querySelector('img')?.getAttribute('src')).toBe(alternateImage);
      } else if (change === 'newer position') {
        expect.soft(app.status()).toContain('Page navigation was canceled because a newer saved position was confirmed.');
      }
      expect.soft(document.activeElement).toBe(app.control('check'));
      const visits = change === 'same evidence' ? 1 : 0;
      if (visits) expect.soft(vi.mocked(boundary.savePosition).mock.calls[0]?.[1]).toEqual(positions[1]);
      expectDecisionEffects(boundary, visits, 0, 0, first === 'page first' ? 1 : visits);

      press(app, 'back', ' ');
      const cold = service(confirmed(structuredClone(durable)));
      vi.mocked(cold.readPage).mockImplementation(read);
      const reopened = mount(entry === editor ? history : editor, cold);
      await flush();
      expect.soft(cold.readPage).toHaveBeenNthCalledWith(1, binding, durable.position);
      expect.soft(reopened.root.querySelector('img')?.alt).toBe(`Saved CV page ${ordinal} of 3`);
      expectDecisionEffects(cold, 0, 0, 0);
    },
  );

  it.each(directions)('leaves a distinct pending page reservation available for its writer from %s',
    async (entry, reopened) => {
      const { value, positions, display } = continuityReview(3, 1);
      value.positionRevision = 1;
      const boundary = service(confirmed(structuredClone(value)));
      const page = deferred<DisplayPage | null>();
      const operationId = value.request.operationId;
      const otherOrder = { operationId, revision: 2, visitId: 'independent-page-three' };
      let issued = 1;
      const publish: InspectionService['savePosition'] = async (_, position, order) => {
        if (order.revision <= value.positionRevision) return { outcome: 'refused', reason: 'revision_changed' };
        value.position = position;
        value.positionRevision = order.revision;
        return { outcome: 'saved', position, order };
      };
      vi.mocked(boundary.readPage).mockImplementation(async (_, target) => display(target.page.ordinal));
      vi.mocked(boundary.reservePosition).mockImplementation(async (_, position, operation, basis, visit) => {
        expect(operation).toBe(operationId);
        expect(visit.predecessorId).not.toBe(otherOrder.visitId);
        return basis === issued ? { outcome: 'reserved', position, order: { operationId, revision: ++issued, visitId: visit.id } }
          : { outcome: 'refused', reason: 'revision_changed' };
      });
      vi.mocked(boundary.savePosition).mockImplementation(publish);
      const app = mount(entry, boundary);
      await flush();
      vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
      press(app, 'next', ' ');
      await flush();
      issued = otherOrder.revision;
      page.resolve(display(2));
      await flush();

      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      expect.soft(document.activeElement).toBe(app.control('next'));
      expect.soft(app.status()).toContain('The last viewed page position could not be confirmed.');
      expect.soft(value.position).toEqual(positions[0]);
      expect.soft(value.positionRevision).toBe(1);
      expect.soft(await publish(binding, positions[2], otherOrder)).toEqual({
        outcome: 'saved', position: positions[2], order: otherOrder,
      });
      expectDecisionEffects(boundary, 0, 0, 0, 1);
      press(app, 'back', ' ');
      const cold = service(confirmed(structuredClone(value)));
      vi.mocked(cold.readPage).mockImplementation(async (_, target) => display(target.page.ordinal));
      const other = mount(reopened, cold);
      await flush();
      expect.soft(other.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect.soft(document.activeElement).toBe(other.root.querySelector('h1'));
      expectDecisionEffects(cold, 0, 0, 0);
    });

  it.each(directions)('keeps the competing page when its native writer publishes before the stale reservation returns from %s',
    async (entry, reopened) => {
      const { value, positions, display } = continuityReview(3, 1);
      value.positionRevision = 1;
      const durable = structuredClone(value);
      const boundary = service(confirmed(structuredClone(value)));
      const operationId = value.request.operationId;
      const held = deferred<AdmissionReadback>();
      const page = deferred<DisplayPage | null>();
      let advanced = false;
      const revisions: number[] = [];
      vi.mocked(boundary.readPage).mockImplementation(async (_, target) => display(target.page.ordinal));
      vi.mocked(boundary.reservePosition).mockImplementation(async (_, position, operation, fence, visit) => {
        expect(operation).toBe(operationId);
        if (!advanced) {
          expect(fence).toBe(1);
          expect(position).toEqual(positions[1]);
          advanced = true;
          durable.position = positions[2];
          durable.positionRevision = 2;
          return { outcome: 'refused', reason: 'revision_changed' };
        }
        if (fence < durable.positionRevision) return { outcome: 'refused', reason: 'revision_changed' };
        expect(fence).toBe(durable.positionRevision);
        return { outcome: 'reserved', position, order: { operationId, revision: durable.positionRevision + 1, visitId: visit.id } };
      });
      vi.mocked(boundary.savePosition).mockImplementation(async (_, position, order) => {
        revisions.push(order.revision);
        durable.position = position;
        durable.positionRevision = order.revision;
        return { outcome: 'saved', position, order };
      });
      const app = mount(entry, boundary);
      await flush();
      vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
      vi.mocked(boundary.check).mockReturnValueOnce(held.promise);
      press(app, 'next', ' ');
      await flush();
      press(app, 'check', ' ');
      page.resolve(display(2));
      await flush();
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      expect.soft(app.status()).toContain('A newer or conflicting visit holds the page position order.');
      expect.soft(durable.position).toEqual(positions[2]);
      expect.soft(durable.positionRevision).toBe(2);
      expect.soft(revisions).toEqual([]);
      held.resolve(confirmed({ ...value, position: positions[2], positionRevision: 2 }));
      await flush();
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect.soft(app.status()).toContain('Page navigation was canceled because a newer saved position was confirmed.');
      expect.soft(document.activeElement).toBe(app.control('check'));
      expectDecisionEffects(boundary, 0, 0, 0, 1);

      press(app, 'back', ' ');
      const cold = service(confirmed(structuredClone(durable)));
      vi.mocked(cold.readPage).mockImplementation(async (_, target) => display(target.page.ordinal));
      const other = mount(reopened, cold);
      await flush();
      expect.soft(other.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect.soft(document.activeElement).toBe(other.root.querySelector('h1'));
      expectDecisionEffects(cold, 0, 0, 0);
    });

  it.each([editor, history].flatMap(entry => ['acknowledged before the next visit',
    'acknowledged while the next reservation is pending', 'durable with its reply pending']
    .map(predecessor => ({ entry, predecessor }))))(
    'keeps the later deliberate page when the predecessor is $predecessor from $entry',
    async ({ entry, predecessor }) => {
      const { value, positions, display } = continuityReview(3, 3);
      value.positionRevision = 1;
      const pending = deferred<PositionReservation>();
      const previousWrite = deferred<void>();
      const boundary = service(confirmed(structuredClone(value)));
      vi.mocked(boundary.readPage).mockImplementation(async (_, target) => display(target.page.ordinal));
      vi.mocked(boundary.savePosition).mockImplementation(async (_, position, order) => {
        if (position.page.ordinal === 2 && predecessor !== 'durable with its reply pending') await previousWrite.promise;
        value.position = position;
        value.positionRevision = order.revision;
        if (position.page.ordinal === 2 && predecessor === 'durable with its reply pending') await previousWrite.promise;
        return { outcome: 'saved', position, order };
      });
      const app = mount(entry, boundary);
      await flush();
      press(app, 'previous', ' ');
      await flush();
      if (predecessor === 'acknowledged before the next visit') {
        previousWrite.resolve();
        await flush();
        expect(value.positionRevision).toBe(2);
      }
      vi.mocked(boundary.reservePosition).mockReturnValueOnce(pending.promise);
      press(app, 'next', ' ');
      await flush();
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      if (predecessor === 'acknowledged while the next reservation is pending') {
        expect(value.positionRevision).toBe(1);
        previousWrite.resolve();
        await flush();
      }
      expect(value.position).toEqual(positions[1]);
      expect(value.positionRevision).toBe(2);
      const earlierVisit = vi.mocked(boundary.reservePosition).mock.calls[0][4];
      const visit = vi.mocked(boundary.reservePosition).mock.calls[1][4];
      expect(boundary.reservePosition).toHaveBeenLastCalledWith(binding, positions[2], value.request.operationId,
        predecessor === 'acknowledged before the next visit' ? 2 : 1, predecessor === 'acknowledged before the next visit'
          ? { id: visit.id } : { id: visit.id, predecessorId: earlierVisit.id });
      const reads = vi.mocked(boundary.readPage).mock.calls.length;
      vi.mocked(boundary.check).mockResolvedValueOnce(confirmed(structuredClone(value)));
      press(app, 'check', ' ');
      await flush();
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect.soft(boundary.readPage).toHaveBeenNthCalledWith(reads + 1, binding, positions[2]);
      expect.soft(app.status()).toContain('Inspection confirmed');
      expect.soft(document.activeElement).toBe(app.control('check'));
      expect(boundary.savePosition).toHaveBeenCalledTimes(1);
      previousWrite.resolve();
      pending.resolve({ outcome: 'reserved', position: positions[2],
        order: { operationId: value.request.operationId, revision: 3, visitId: visit.id } });
      await flush();
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect(value.position).toEqual(positions[2]);
      expect(value.positionRevision).toBe(3);
      expectDecisionEffects(boundary, 2, 0, 0);
    },
  );

  it.each([editor, history].flatMap(entry => ['unconfirmed', 'lost'].flatMap(result =>
    ['Check first', 'publication reply first'].map(first => ({ entry, result, first })))))(
    'keeps the deliberate page through stale passive Check and a $result publication reply from $entry ($first)',
    async ({ entry, result, first }) => {
      const { value, positions, display } = continuityReview(3, 1);
      value.positionRevision = 1;
      const boundary = service(confirmed(structuredClone(value)));
      const write = deferred<PositionWrite>();
      const readback = deferred<AdmissionReadback>();
      vi.mocked(boundary.readPage).mockImplementation(async (_, target) => display(target.page.ordinal));
      vi.mocked(boundary.savePosition).mockReturnValueOnce(write.promise);
      const app = mount(entry, boundary);
      await flush();
      press(app, 'next', ' ');
      await flush();
      const stale = confirmed(structuredClone(value));
      const [, position, order] = vi.mocked(boundary.savePosition).mock.calls[0];
      press(app, 'zoom-in', ' ');
      press(app, 'pan-right', ' ');
      press(app, 'pan-down', ' ');
      const viewport = app.root.querySelector<HTMLElement>('[aria-label="Page image"]')!;
      const text = app.root.querySelector('pre')!.firstChild!;
      const selection = document.getSelection()!;
      app.control('check')!.focus();
      // Capture a backward selection still present at dispatch in the mounted DOM.
      selection.setBaseAndExtent(text, 7, text, 0);
      vi.mocked(boundary.check).mockReturnValueOnce(readback.promise);
      press(app, 'check', ' ');
      expect(selection.toString()).toBe('Ordered');
      if (first === 'Check first') {
        readback.resolve(stale);
        await flush();
        expect.soft(app.status()).toContain('Inspection confirmed');
        expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      }
      value.position = position;
      value.positionRevision = order.revision;
      if (result === 'lost') write.reject();
      else write.resolve({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
      await flush();
      expect(app.root.textContent).toContain('The last viewed page position could not be confirmed.');
      if (first === 'publication reply first') {
        readback.resolve(stale);
        await flush();
      }
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      expect.soft(app.status()).toContain('The last viewed page position could not be confirmed.');
      expect.soft(document.activeElement).toBe(app.control('check'));
      expect.soft(app.root.querySelector('[aria-label="Page image"]')).toBe(viewport);
      expect.soft(viewport.querySelector('img')?.style.width).toBe('125%');
      expect.soft([viewport.scrollLeft, viewport.scrollTop]).toEqual([100, 100]);
      expect.soft(selection.toString()).toBe('Ordered');
      expect.soft([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset])
        .toEqual([text, 7, text, 0]);
      expectDecisionEffects(boundary, 1, 0, 0);

      vi.mocked(boundary.check).mockResolvedValueOnce(confirmed(structuredClone(value)));
      press(app, 'check', ' ');
      await flush();
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      expect(app.status()).not.toContain('The last viewed page position could not be confirmed.');
      value.position = positions[2];
      value.positionRevision++;
      vi.mocked(boundary.check).mockResolvedValueOnce(confirmed(structuredClone(value)));
      press(app, 'check', ' ');
      await flush();
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      const replacement = app.root.querySelector<HTMLElement>('[aria-label="Page image"]')!;
      expect(replacement).not.toBe(viewport);
      expect(replacement.querySelector('img')?.style.width).toBe('100%');
      expect([replacement.scrollLeft, replacement.scrollTop]).toEqual([0, 0]);
      expect(selection.toString()).toBe('');
      expect(document.activeElement).toBe(app.control('check'));
      expectDecisionEffects(boundary, 1, 0, 0);
    },
  );

  it.each(directions.flatMap(([entry, reopened]) => ['silent reply', 'late reply', 'late delivery'].map(fault => ({
    entry, reopened, fault,
  }))))('dispatches the later deliberate visit after an earlier reservation has a $fault from $entry to $reopened', async ({
    entry, reopened, fault,
  }) => {
    vi.useFakeTimers();
    const { value, positions, display } = continuityReview(3, 2);
    value.positionRevision = 1;
    value.request = request(entry === editor ? 'silent-receipt-reservation' : 'silent-history-reservation');
    const release = deferred<void>();
    const beforeService = service(confirmed(structuredClone(value)));
    const afterService = service(confirmed(structuredClone(value)));
    const issued = new Map<number, { position: ResumePosition; visitId: string }>();
    const reservations: PositionReservation[] = [];
    let lastIssuedRevision = 1;
    const operationId = value.request.operationId;
    const reserve: InspectionService['reservePosition'] = async (saved, position, operation, expected, visit) => {
      expect(saved).toEqual(binding);
      expect(operation).toBe(operationId);
      let reply: PositionReservation;
      if (expected !== value.positionRevision
        || (expected !== lastIssuedRevision && visit.predecessorId !== issued.get(lastIssuedRevision)?.visitId)) {
        reply = { outcome: 'refused', reason: 'revision_changed' };
      } else {
        const revision = ++lastIssuedRevision;
        issued.set(revision, { position, visitId: visit.id });
        reply = { outcome: 'reserved', position, order: { operationId, revision, visitId: visit.id } };
      }
      reservations.push(reply);
      return reply;
    };
    for (const boundary of [beforeService, afterService]) {
      vi.mocked(boundary.readPage).mockImplementation(async (_, target) => display(target.page.ordinal));
    }
    vi.mocked(beforeService.reservePosition).mockImplementationOnce(async (...args) => {
      if (fault === 'late delivery') await release.promise;
      const reply = await reserve(...args);
      if (fault !== 'late delivery') await release.promise;
      return reply;
    });
    vi.mocked(afterService.reservePosition).mockImplementation(reserve);
    vi.mocked(afterService.savePosition).mockImplementation(async (_, position, reserved) => {
      expect(issued.get(reserved.revision)).toEqual({ position, visitId: reserved.visitId });
      value.position = position;
      value.positionRevision = reserved.revision;
      return { outcome: 'saved', position, order: reserved };
    });
    const before = mount(entry, beforeService);
    await flush();
    press(before, 'previous', ' ');
    await flush();
    expect(before.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
    const earlierVisit = vi.mocked(beforeService.reservePosition).mock.calls[0][4];
    expect(beforeService.reservePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[0], operationId, 1,
      expect.objectContaining({ id: expect.any(String) }));
    press(before, 'back', ' ');
    const after = mount(reopened, afterService);
    await flush();
    press(after, 'next', ' ');
    await flush();
    expect(after.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
    await vi.advanceTimersByTimeAsync(4_999);
    expect(afterService.reservePosition).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    const visit = vi.mocked(afterService.reservePosition).mock.calls[0][4];
    const order = { operationId, revision: fault === 'late delivery' ? 2 : 3, visitId: visit.id };
    expect.soft(afterService.reservePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[2], operationId, 1,
      { id: visit.id, predecessorId: earlierVisit.id });
    expect.soft(afterService.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[2], order);
    expect.soft(beforeService.savePosition).not.toHaveBeenCalled();
    expect.soft(value.position).toEqual(positions[2]);
    if (fault !== 'silent reply') release.resolve();
    await vi.advanceTimersByTimeAsync(55_000);
    expect.soft(reservations.map(reply => reply.outcome)).toEqual(fault === 'late delivery'
      ? ['reserved', 'refused'] : ['reserved', 'reserved']);
    expect.soft(beforeService.savePosition).not.toHaveBeenCalled();
    expect(afterService.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
    expect(afterService.recordCheck).not.toHaveBeenCalled();
    expect(afterService.decide).not.toHaveBeenCalled();
    expect(afterService.admit).not.toHaveBeenCalled();
    press(after, 'back', ' ');
    const coldBoundary = service(confirmed(structuredClone(value)));
    vi.mocked(coldBoundary.readPage).mockImplementation(async (_, target) => display(target.page.ordinal));
    const cold = mount(entry, coldBoundary);
    await flush();
    expect.soft(coldBoundary.readPage).toHaveBeenNthCalledWith(1, binding, positions[2]);
    expect.soft(cold.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
    expect(document.activeElement).toBe(cold.root.querySelector('h1'));
    expectDecisionEffects(coldBoundary, 0, 0, 0);
  });

  it.each(directions)('keeps native reservation delivery ordered when a visit reply is lost across %s and %s', async (entry, reopened) => {
    const { value, positions, display } = continuityReview(3, 2);
    const held = deferred<PositionReservation>();
    const beforeService = service(confirmed(structuredClone(value)));
    const afterService = service(confirmed(structuredClone(value)));
    vi.mocked(beforeService.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
    vi.mocked(afterService.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
    vi.mocked(beforeService.reservePosition).mockReturnValueOnce(held.promise);
    const operationId = value.request.operationId;
    vi.mocked(afterService.reservePosition).mockImplementationOnce(async (_, position, operation, expected, visit) => {
      const earlierVisit = vi.mocked(beforeService.reservePosition).mock.calls[0][4];
      expect(operation).toBe(operationId);
      expect(expected).toBe(0);
      expect(visit.predecessorId).toBe(earlierVisit.id);
      return { outcome: 'reserved', position, order: { operationId, revision: 2, visitId: visit.id } };
    });
    const before = mount(entry, beforeService);
    await flush();
    press(before, 'previous', ' ');
    await flush();
    expect(before.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
    expect(beforeService.reservePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[0], operationId, 0, expect.objectContaining({ id: expect.any(String) }));
    expect(beforeService.savePosition).not.toHaveBeenCalled();
    press(before, 'back', ' ');
    const after = mount(reopened, afterService);
    await flush();
    press(after, 'next', ' ');
    await flush();
    expect(after.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
    expect(afterService.reservePosition).not.toHaveBeenCalled();
    expect(afterService.savePosition).not.toHaveBeenCalled();
    held.reject();
    await flush();
    expect(beforeService.savePosition).not.toHaveBeenCalled();
    expect(afterService.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[2], positionOrder(operationId, 2));
    expect(document.activeElement).toBe(after.control('previous'));
    expectDecisionEffects(afterService, 1, 0, 0);
  });

  it.each(directions.flatMap(([entry, reopened]) => (['earlier', 'later'] as const).flatMap(first =>
    [false, true].map(lost => ({ entry, reopened, first, lost })))))(
    'restores the latest cross-entry visit after $first publication first and lost acknowledgement $lost from $entry to $reopened',
    async ({ entry, reopened, first, lost }) => {
      const { value, positions, display } = continuityReview(3, 2);
      const release = [deferred<void>(), deferred<void>()];
      const commits: number[] = [];
      const refused: number[] = [];
      const beforeService = service(confirmed(structuredClone(value)));
      const afterService = service(confirmed(structuredClone(value)));
      const reserved = new Map<number, { position: ResumePosition; visitId: string }>();
      let issued = value.positionRevision;
      for (const boundary of [beforeService, afterService]) {
        vi.mocked(boundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
        vi.mocked(boundary.reservePosition).mockImplementation(async (saved, position, operationId, expected, visit) => {
          expect(saved).toEqual(binding);
          expect(operationId).toBe(value.request.operationId);
          if (expected !== value.positionRevision
            || (expected !== issued && visit.predecessorId !== reserved.get(issued)?.visitId)) {
            return { outcome: 'refused', reason: 'revision_changed' };
          }
          const revision = ++issued;
          reserved.set(revision, { position, visitId: visit.id });
          return { outcome: 'reserved', position, order: { operationId, revision, visitId: visit.id } };
        });
        vi.mocked(boundary.savePosition).mockImplementation(async (saved, position, order) => {
          expect(saved).toEqual(binding);
          expect(order.operationId).toBe(value.request.operationId);
          const ordinal = position.page.ordinal;
          expect(reserved.get(order.revision)).toEqual({ position, visitId: order.visitId });
          await release[ordinal === 1 ? 0 : 1].promise;
          if (order.revision <= value.positionRevision) {
            refused.push(ordinal);
            return { outcome: 'refused', reason: 'revision_changed' };
          }
          value.position = position;
          value.positionRevision = order.revision;
          commits.push(ordinal);
          if (lost && ordinal === 3) throw new Error('Synthetic publication acknowledgement lost');
          return { outcome: 'saved', position, order };
        });
      }
      const before = mount(entry, beforeService);
      await flush();
      press(before, 'previous', ' ');
      await flush();
      expect(before.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
      expect(document.activeElement).toBe(before.control('next'));
      press(before, 'back', ' ');
      before.view.dispose();
      const after = mount(reopened, afterService);
      await flush();
      expect(after.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      press(after, 'next', ' ');
      await flush();
      expect(after.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      const [, olderPage, olderOrder] = vi.mocked(beforeService.savePosition).mock.calls[0];
      const [, newerPage, newerOrder] = vi.mocked(afterService.savePosition).mock.calls[0];
      expect.soft(olderPage).toEqual(positions[0]);
      expect.soft(newerPage).toEqual(positions[2]);
      expect.soft(newerOrder.revision).toBeGreaterThan(olderOrder.revision);
      const publication = first === 'earlier' ? [0, 1] : [1, 0];
      for (const index of publication) {
        release[index].resolve();
        await flush();
      }
      expect.soft(commits).toEqual(first === 'earlier' ? [1, 3] : [3]);
      expect.soft(refused).toEqual(first === 'earlier' ? [] : [1]);
      expect.soft(value.position).toEqual(positions[2]);
      expect.soft(after.status().includes('could not be confirmed')).toBe(lost);
      expect.soft(after.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expectDecisionEffects(beforeService, 1, 0, 0);
      expect(afterService.reservePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[2],
        value.request.operationId, 0, { id: newerOrder.visitId, predecessorId: olderOrder.visitId });
      expectDecisionEffects(afterService, 1, 0, 0);
      press(after, 'back', ' ');
      const coldBoundary = service(confirmed(structuredClone(value)));
      vi.mocked(coldBoundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
      const cold = mount(entry, coldBoundary);
      await flush();
      expect.soft(coldBoundary.readPage).toHaveBeenNthCalledWith(1, binding, positions[2]);
      expect.soft(cold.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect(document.activeElement).toBe(cold.root.querySelector('h1'));
      expectDecisionEffects(coldBoundary, 0, 0, 0);
    },
  );

  const nativePositionBridge = process.env.INSPECTION_POSITION_NATIVE;
  const recoverySchedules = [
    'recovers an exact order after temporary artifact refusal',
    'recovers the exact owner exit before Save',
    'holds a live owner until its exact order publishes',
    'reads the original publication after an uncertain Save',
    'keeps the order held when the original owner witness is unavailable',
  ] as const;
  it.skipIf(!nativePositionBridge).each(directions.flatMap(([entry, reopened]) =>
    recoverySchedules.map(schedule => ({ entry, reopened, schedule }))))(
    '$schedule from $entry through $reopened',
    async ({ entry, reopened, schedule }) => {
      vi.useFakeTimers();
      const fs = await import('node:fs');
      const path = await import('node:path');
      const { tmpdir } = await import('node:os');
      const { spawn } = await import('node:child_process');
      const mailbox = fs.mkdtempSync(path.join(process.env.INSPECTION_POSITION_EVIDENCE ?? tmpdir(), 'position-process-'));
      const log = fs.openSync(path.join(mailbox, 'native.log'), 'w', 0o600);
      const child = spawn(nativePositionBridge!, ['--exact', 'state::tests::reading_position_process_bridge',
        '--nocapture'], { env: { ...process.env, INSPECTION_POSITION_MAILBOX: mailbox }, stdio: ['ignore', log, log] });
      const stopped = new Promise<number | null>((resolve, reject) => {
        child.once('error', reject);
        child.once('exit', resolve);
      });
      const wait = new Int32Array(new SharedArrayBuffer(4));
      let sequence = 0;
      function read<T>(name: string): T {
        const file = path.join(mailbox, name);
        const deadline = vi.getRealSystemTime() + 8_000;
        while (!fs.existsSync(file)) {
          if (vi.getRealSystemTime() >= deadline) {
            throw new Error(`Native reply missing for ${name}\n${fs.readFileSync(path.join(mailbox, 'native.log'), 'utf8')}`);
          }
          Atomics.wait(wait, 0, 0, 2);
        }
        return JSON.parse(fs.readFileSync(file, 'utf8')) as T;
      }
      function call<T>(command: string, fields: Record<string, unknown> = {}) {
        const index = ++sequence;
        const pending = path.join(mailbox, 'request-pending');
        fs.writeFileSync(pending, JSON.stringify({ command, ...fields }), { mode: 0o600 });
        fs.renameSync(pending, path.join(mailbox, `request-${index}.json`));
        return read<T>(`reply-${index}.json`);
      }
      type Order = { operationId: string; revision: number; visitId: string };
      type Owner = { pid: number; order: Order };
      type Publication = Owner & { write: PositionWrite; exitCode: number | null };
      type Cold = { pid: number; exitCode: number; snapshot: string; attempts: number; check: AdmissionReadback;
        pending: { revision: number; visit?: { id: string }; owner?: { pid: number }; artifactRefused?: boolean }[] };
      try {
        const { binding: bound, pages, texts, pid } = read<{ binding: SavedBinding; pages: PageSet;
          texts: string[]; pid: number }>('ready.json');
        const position = (ordinal: number) => ({ evidence: pages.key, page: pages.pages[ordinal - 1].key });
        const cold = () => call<Cold>('read');
        const attemptOf = (state: Cold) => {
          if (state.check.outcome !== 'confirmed') throw new Error(JSON.stringify(state.check));
          return state.check.attempt;
        };
        const saves: PositionWrite[] = [];
        const reserves: PositionReservation[] = [];
        function endpoint() {
          const boundary = service();
          vi.mocked(boundary.check).mockImplementation(async query => call('check', { query }));
          vi.mocked(boundary.readPage).mockImplementation(async (saved, page) => {
            expect(saved).toEqual(bound);
            expect(page).toEqual(position(page.page.ordinal));
            const index = page.page.ordinal - 1;
            return { ...pages.pages[index], evidence: pages.key, text: texts[index], imageData: image };
          });
          vi.mocked(boundary.reservePosition).mockImplementation(async (saved, page, operation, basis, visit) => {
            expect(saved).toEqual(bound);
            const reply = call<PositionReservation>('reserve', { position: page, operation, basis, visit });
            reserves.push(reply);
            return reply;
          });
          vi.mocked(boundary.savePosition).mockImplementation(async (saved, page, order) => {
            expect(saved).toEqual(bound);
            const reply = call<PositionWrite>('save', { position: page, order });
            saves.push(reply);
            return reply;
          });
          return boundary;
        }
        const first = endpoint();
        const later = endpoint();
        const view = (label: string, boundary: InspectionService) => mountIn(document, label, boundary, undefined, [], bound);
        const shown = (app: Mounted) => app.root.querySelector('img')?.alt;
        const initial = view(entry, first);
        await flush();
        const seed = cold();
        expect(shown(initial)).toBe('Saved CV page 1 of 3');
        const owner = call<Owner>('hold');
        const reserved = cold();
        expect(reserved.pending.at(-1)).toMatchObject({ revision: owner.order.revision,
          visit: { id: owner.order.visitId }, owner: { pid: owner.pid } });
        const [refusal, exited, live, uncertain, unproved] = recoverySchedules.map(name => schedule === name);
        const artifact = refusal ? call<Owner & { write: PositionWrite; before: boolean; missing: boolean; restored: boolean }>('refuse') : null;
        const legacyOrder = unproved ? call<Order>('withhold_owner_witness') : null;
        const exit = exited || unproved ? call('exit') : null;
        const publication = uncertain ? call<Publication>('publish', { route: 'uncertain' }) : null;
        const liveness = live || refusal ? call('alive') : null;
        const original = cold();

        const counts = () => ({ reserve: reserves.length, save: saves.length,
          credit: [first, later].reduce((count, item) => count + vi.mocked(item.recordCheck).mock.calls.length, 0),
          decision: [first, later].reduce((count, item) => count + vi.mocked(item.decide).mock.calls.length, 0) });
        const beforeCheck = counts();
        press(initial, 'check', ' ');
        await flush();
        const checkStatus = initial.status();
        const checkRetainedFocus = document.activeElement === initial.control('check');
        const checked = cold();
        const afterCheck = counts();
        const checkQuery = vi.mocked(first.check).mock.lastCall?.[0];
        const lateBeforeNavigation = (refusal || exited) ? {
          reserve: call<PositionReservation>('reserve', { position: position(3), operation: owner.order.operationId,
            basis: 1, visit: { id: owner.order.visitId } }),
          save: call<PositionWrite>('save', { position: position(3), order: owner.order }),
          readback: cold(),
        } : null;
        press(initial, 'back', ' ');
        initial.view.dispose();
        const remounted = view(reopened, later);
        await flush();
        const reopenedFocus = document.activeElement;
        const reopenedPage = shown(remounted);
        press(remounted, uncertain ? 'previous' : 'next', ' ');
        await flush();
        const navigationStatus = remounted.status();
        const navigated = cold();
        const late = unproved ? null : live || refusal
          ? call<Publication>('publish', { route: live ? 'save' : 'late' })
          : { ...owner, write: call<PositionWrite>('save', { position: position(3), order: owner.order }), exitCode: null };
        const lateReservation = (refusal || exited) ? call<PositionReservation>('reserve', {
          position: position(3), operation: owner.order.operationId, basis: 1, visit: { id: owner.order.visitId },
        }) : null;
        const final = cold();
        const finalBoundary = endpoint();
        const finalView = view(entry, finalBoundary);
        await flush();
        const finalPage = shown(finalView);

        const measurements = { entry, reopened, schedule, pid, owner, artifact, exit, publication, liveness, legacyOrder,
          seed, reserved, original, checked, lateBeforeNavigation, navigated, late, lateReservation, final, finalPage,
          reopenedPage, checkStatus, checkQuery, checkRetainedFocus, navigationStatus, beforeCheck, afterCheck,
          counts: counts(), reserves, saves };
        fs.writeFileSync(path.join(mailbox, 'measurement.json'), JSON.stringify(measurements, null, 2), { mode: 0o600 });

        const coldStates = [seed, reserved, original, checked, navigated, final,
          ...(lateBeforeNavigation ? [lateBeforeNavigation.readback] : [])];
        expect(new Set([pid, owner.pid, ...coldStates.map(state => state.pid)]).size).toBe(coldStates.length + 2);
        for (const state of coldStates) {
          expect(state.attempts).toBe(1);
          expect(state.exitCode).toBe(0);
          expect(attemptOf(state)).toMatchObject({ checks: [], settlementRevision: 0, decision: null });
        }
        expect.soft(attemptOf(original).position).toEqual(position(uncertain ? 3 : 1));
        expect.soft(attemptOf(original).positionRevision).toBe(uncertain ? 2 : 1);
        expect.soft(checked.snapshot).toBe(original.snapshot);
        expect.soft(checkQuery).toEqual({ kind: 'original_operation', request: attemptOf(original).request });
        expect.soft(afterCheck).toEqual({ reserve: 0, save: 0, credit: 0, decision: 0 });
        expect.soft(checkRetainedFocus).toBe(true);
        expect.soft(reopenedFocus).toBe(remounted.root.querySelector('h1'));
        expect.soft(reopenedPage).toBe(`Saved CV page ${uncertain ? 3 : 1} of 3`);
        expect.soft(counts()).toMatchObject({ credit: 0, decision: 0 });
        for (const boundary of [first, later, finalBoundary]) {
          expect.soft(boundary.admit).not.toHaveBeenCalled();
          expect.soft(boundary.continueAdmission).not.toHaveBeenCalled();
        }
        if (refusal) {
          expect.soft(artifact).toEqual({ ...owner, before: true, missing: true, restored: true,
            write: { outcome: 'refused', reason: 'evidence_unconfirmed' } });
          expect.soft(original.pending.at(-1)).toMatchObject({ artifactRefused: true, visit: { id: owner.order.visitId } });
        }
        if (exited || unproved) expect.soft(exit).toEqual({ pid: owner.pid, signal: 9, saveReleased: false });
        if (live || refusal) expect.soft(liveness).toEqual({ pid: owner.pid, alive: true });
        if (uncertain) {
          expect.soft(publication).toMatchObject({ ...owner, exitCode: 0, write: { outcome: 'unconfirmed' } });
          expect.soft(attemptOf(checked).positionVisitId).toBe(owner.order.visitId);
        }
        if (lateBeforeNavigation) {
          expect.soft(lateBeforeNavigation.reserve).toEqual({ outcome: 'refused', reason: 'changed_intent' });
          expect.soft(lateBeforeNavigation.save).toEqual({ outcome: 'refused', reason: 'revision_changed' });
          expect.soft(lateBeforeNavigation.readback.snapshot).toBe(original.snapshot);
          expect.soft(lateReservation).toEqual({ outcome: 'refused', reason: 'revision_changed' });
        }
        if (live || unproved) {
          expect.soft(reserves).toEqual([{ outcome: 'refused', reason: 'revision_changed' }]);
          expect.soft(saves).toHaveLength(0);
          expect.soft(navigated.snapshot).toBe(original.snapshot);
          if (unproved) {
            expect.soft(legacyOrder).toEqual(owner.order);
            expect.soft(final.pending.at(-1)).toMatchObject({ visit: { id: owner.order.visitId } });
            expect.soft(final.pending.at(-1)?.owner).toBeUndefined();
            expect.soft(final.snapshot).toBe(original.snapshot);
            expect.soft(finalPage).toBe('Saved CV page 1 of 3');
          } else {
            expect.soft(late).toMatchObject({ ...owner, exitCode: 0, write: { outcome: 'saved' } });
            expect.soft(attemptOf(final).positionVisitId).toBe(owner.order.visitId);
            expect.soft(finalPage).toBe('Saved CV page 3 of 3');
          }
        } else {
          expect.soft(reserves.at(-1)).toMatchObject({ outcome: 'reserved', order: { revision: 3 } });
          if (refusal || exited) expect.soft(reserves.at(-1)).toMatchObject({ retiredPredecessor: owner.order });
          expect.soft(saves.at(-1)).toMatchObject({ outcome: 'saved', position: position(2) });
          expect.soft(attemptOf(navigated)).toMatchObject({ position: position(2), positionRevision: 3 });
          expect.soft(late?.write).toEqual({ outcome: 'refused', reason: 'revision_changed' });
          expect.soft(final.snapshot).toBe(navigated.snapshot);
          expect.soft(finalPage).toBe('Saved CV page 2 of 3');
        }
      } finally {
        if (fs.existsSync(path.join(mailbox, 'ready.json'))) call('stop');
        else child.kill();
        fs.closeSync(log);
        expect(await stopped).toBe(0);
        if (!process.env.INSPECTION_POSITION_EVIDENCE) fs.rmSync(mailbox, { recursive: true, force: true });
      }
    },
    30_000,
  );

  it.each(directions.flatMap(([entry, reopened]) => [
    'exact success', 'lost reply', 'uncertain publication', 'refusal', 'stale revision', 'wrong operation', 'wrong evidence',
  ].map(result => ({ entry, reopened, result }))))(
    'keeps the deliberate viewport through position $result from $entry and checks the durable page in $reopened',
    async ({ entry, reopened, result }) => {
      const { value, set, positions, display } = continuityReview(3, 1);
      value.positionRevision = 12;
      value.checks = [];
      const boundary = service(confirmed(structuredClone(value)));
      const reply = deferred<PositionWrite>();
      const expectedOrder = positionOrder(value.request.operationId, 13);
      const stored = result !== 'refusal';
      let commits = 0;
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
      vi.mocked(boundary.savePosition).mockImplementation(async (saved, position, order) => {
        expect(saved).toEqual(binding);
        expect(position).toEqual(positions[1]);
        expect(order).toEqual(expectedOrder);
        if (stored) {
          commits++;
          value.position = position;
          value.positionRevision = order.revision;
          value.positionVisitId = order.visitId;
        }
        return reply.promise;
      });
      const app = mount(entry, boundary);
      await flush();
      expectIdentity(app, value);
      press(app, 'next', ' ');
      await flush();
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      expect(document.activeElement).toBe(app.control('next'));
      press(app, 'zoom-in', ' ');
      press(app, 'pan-right', ' ');
      press(app, 'pan-down', ' ');
      const viewport = app.root.querySelector<HTMLElement>('[aria-label="Page image"]')!;
      const shownImage = viewport.querySelector('img');
      const text = app.root.querySelector('pre');
      expect([viewport.scrollLeft, viewport.scrollTop]).toEqual([100, 100]);
      expect(shownImage?.style.width).toBe('125%');
      const [, , order] = vi.mocked(boundary.savePosition).mock.calls[0];
      const saved = { outcome: 'saved', position: positions[1], order } as const;
      switch (result) {
        case 'exact success': reply.resolve(saved); break;
        case 'lost reply': reply.reject(); break;
        case 'uncertain publication': reply.resolve({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' }); break;
        case 'refusal': reply.resolve({ outcome: 'refused', reason: 'evidence_unconfirmed' }); break;
        case 'stale revision': reply.resolve({ ...saved, order: { ...order, revision: 12 } }); break;
        case 'wrong operation': reply.resolve({ ...saved, order: { ...order, operationId: 'earlier-inspection' } }); break;
        case 'wrong evidence': reply.resolve({ ...saved, position: {
          ...saved.position, evidence: { ...set.key, pageSetDigest: hash('c') },
        } }); break;
        default: throw new Error('Unknown position outcome');
      }
      await flush();
      const hold = 'The last viewed page position could not be confirmed.';
      expect(app.status()?.includes(hold)).toBe(result !== 'exact success');
      expect(app.status()?.includes('The exact evidence could not be verified.')).toBe(result === 'refusal');
      expect(app.root.querySelector('[aria-label="Page image"]')).toBe(viewport);
      expect(viewport.querySelector('img')).toBe(shownImage);
      expect([viewport.scrollLeft, viewport.scrollTop]).toEqual([100, 100]);
      expect(shownImage?.style.width).toBe('125%');
      expect(app.root.querySelector('pre')).toBe(text);
      expect(text?.textContent).toBe(display(2).text);
      expect(document.activeElement).toBe(app.control('pan-down'));
      expect(app.root.textContent).toContain('Readability · Unverified');
      expect(app.control('reviewed')).toBeNull();
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[1], expectedOrder);
      expect(boundary.readPage).toHaveBeenCalledTimes(4);
      expect(commits).toBe(stored ? 1 : 0);
      expectDecisionEffects(boundary, 1, 0, 0);

      if (result === 'uncertain publication') {
        press(app, 'next', ' ');
        await flush();
        expect(app.status()).toBe('Check this inspection to read back the original page position Save.');
        expect(boundary.reservePosition).toHaveBeenCalledTimes(1);
        expect(boundary.savePosition).toHaveBeenCalledTimes(1);
      }
      vi.mocked(boundary.check).mockResolvedValueOnce(confirmed(structuredClone(value)));
      press(app, 'check', ' ');
      await flush();
      const ordinal = stored ? 2 : 1;
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(boundary.readPage).toHaveBeenNthCalledWith(5, binding, positions[ordinal - 1]);
      expect(app.status()).not.toContain(hold);
      expect(app.status()).not.toContain('The original page position Save remains unconfirmed.');
      expectIdentity(app, value);
      expect(app.root.querySelector('img')?.alt).toBe(`Saved CV page ${ordinal} of 3`);
      expect(document.activeElement).toBe(app.control('check'));
      expectDecisionEffects(boundary, 1, 0, 0);

      press(app, 'back', ' ');
      const coldBoundary = service(confirmed(structuredClone(value)));
      vi.mocked(coldBoundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
      const cold = mount(reopened, coldBoundary);
      await flush();
      expectIdentity(cold, value);
      expect(coldBoundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(coldBoundary.readPage).toHaveBeenNthCalledWith(1, binding, positions[ordinal - 1]);
      expect(coldBoundary.readPage).toHaveBeenCalledTimes(3);
      expect(cold.root.querySelector('img')?.alt).toBe(`Saved CV page ${ordinal} of 3`);
      expect(cold.root.querySelector('pre')?.textContent).toBe(display(ordinal).text);
      expect(document.activeElement).toBe(cold.root.querySelector('h1'));
      expect(cold.control('reviewed')).toBeNull();
      expectDecisionEffects(coldBoundary, 0, 0, 0);
    },
  );

  it.each(directions)(
    'ignores the exact position acknowledgement for a retired attempt from %s after opening its successor in %s',
    async (entry, reopened) => {
      const earlier = readyAttempt();
      const boundary = service(confirmed(earlier));
      const reply = deferred<PositionWrite>();
      vi.mocked(boundary.savePosition).mockReturnValueOnce(reply.promise);
      const app = mount(entry, boundary);
      await flush();
      press(app, 'next', ' ');
      await flush();
      const olderPosition = { page: earlier.pages!.pages[1].key, evidence: earlier.pages!.key };
      const [, , olderOrder] = vi.mocked(boundary.savePosition).mock.calls[0];
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, olderPosition, positionOrder(earlier.request.operationId, 1));
      press(app, 'back', ' ');
      expect(document.activeElement).toBe(app.origin);

      const later = readyAttempt(attempt(request('successor-inspection', earlier.attemptId), 'successor-attempt'));
      const successor = service(confirmed(later));
      const cold = mount(reopened, successor);
      await flush();
      expectIdentity(cold, later);
      press(cold, 'zoom-in', ' ');
      press(cold, 'pan-right', ' ');
      const viewport = cold.root.querySelector<HTMLElement>('[aria-label="Page image"]')!;
      const status = cold.status();
      reply.resolve({ outcome: 'saved', position: olderPosition, order: olderOrder });
      await flush();
      expect(app.root.querySelector('img')).toBeNull();
      expect(cold.status()).toBe(status);
      expect(cold.root.querySelector('[aria-label="Page image"]')).toBe(viewport);
      expect(viewport.scrollLeft).toBe(100);
      expect(viewport.querySelector('img')?.style.width).toBe('125%');
      expect(document.activeElement).toBe(cold.control('pan-right'));
      expect(cold.control('reviewed')).toBeNull();
      expectDecisionEffects(boundary, 1, 0, 0);
      expectDecisionEffects(successor, 0, 0, 0);
    },
  );

  function unavailableText(app: Mounted, ordinal = 2) {
    const summary = [...app.root.querySelectorAll('summary')]
      .find(node => node.textContent === `Ordered text for unavailable page ${ordinal}`);
    return summary?.closest('details') ?? null;
  }

  function openUnavailableText(app: Mounted) {
    const details = unavailableText(app)!;
    const summary = details.querySelector('summary')!;
    summary.focus();
    expect(document.activeElement).toBe(summary);
    // jsdom needs the native summary activation after the keyboard event.
    if (summary.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true, cancelable: true }))) summary.click();
    expect(details.open).toBe(true);
    return details;
  }

  it.each([editor, history])(
    'rechecks the unfinished non-displayed page after an exact refusal and ignores the retired cold reply from %s',
    async entry => {
      const { value, set, positions } = threePageReview();
      value.position = positions[2];
      const original: DecisionRequest = { operationId: 'earlier-reviewed-refusal', binding, evidence: set.key,
        settlementRevision: value.settlementRevision, disposition: { kind: 'reviewed' } };
      const refusal = { outcome: 'refused', request: original, reason: 'revision_changed' } as const;
      const boundary = service(confirmed({ ...value, decisionRecovery: refusal }));
      const decision = deferred<typeof refusal>();
      const retired = deferred<DisplayPage | null>();
      const replacement = deferred<DisplayPage | null>();
      let middleReads = 0;
      const display = (ordinal: number, imageData: string | null = image) => ({
        ...set.pages[ordinal - 1], evidence: set.key, imageData, text: `Exact archived text for page ${ordinal}.`,
      });
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => {
        expect(position).toEqual(positions[position.page.ordinal - 1]);
        const ordinal = position.page.ordinal;
        if (ordinal !== 2) return display(ordinal);
        middleReads++;
        if (middleReads === 1) return retired.promise;
        if (middleReads === 2) return replacement.promise;
        return display(ordinal);
      });
      vi.mocked(boundary.checkDecision).mockReturnValueOnce(decision.promise);
      const app = mount(entry, boundary);
      await flush();
      expect(boundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(boundary.readPage).toHaveBeenCalledWith(binding, positions[1]);
      expect(document.activeElement).toBe(app.root.querySelector('h1'));
      expect(app.control('reviewed')).toBeNull();
      press(app, 'check-decision', ' ');
      expect(boundary.checkDecision).toHaveBeenCalledExactlyOnceWith(original);
      decision.resolve(refusal);
      await flush();
      expect(app.status()).toContain('Page checks or findings changed before the decision settled.');
      expect(document.activeElement).toBe(app.control('check'));
      expect(app.control('reviewed')).toBeNull();

      const before = vi.mocked(boundary.readPage).mock.calls.length;
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect.soft(vi.mocked(boundary.readPage).mock.calls.slice(before)).toEqual([
        [binding, positions[2]], [binding, positions[1]],
      ]);
      expect.soft(app.control('reviewed')).toBeNull();
      expect.soft(app.root.textContent).toContain('Historical checks.');
      expect.soft(app.root.textContent).not.toContain('Pages ready for review');
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect(app.root.querySelector('pre')?.textContent).toBe('Exact archived text for page 3.');
      const state = app.status();
      retired.resolve(null);
      await flush();
      expect(app.status()).toBe(state);
      expect.soft(app.control('reviewed')).toBeNull();
      replacement.resolve(display(2, null));
      await flush();
      expect.soft(app.status()).toContain('Page 2 image is unavailable.');
      expect.soft(unavailableText(app)?.textContent).toContain('Exact archived text for page 2.');
      expect.soft(app.control('reviewed')).toBeNull();
      expect(document.activeElement).toBe(app.control('check'));
      expectDecisionEffects(boundary, 0, 0, 1);

      press(app, 'check', ' ');
      await flush();
      expect(app.control('reviewed')).not.toBeNull();
      expect(app.status()).not.toContain('Page 2 image is unavailable.');
      expectDecisionEffects(boundary, 0, 0, 1);
    },
  );

  it.each([editor, history].flatMap(entry => ['native page reply', 'browser image event'].map(pending => ({ entry, pending }))))(
    'keeps the decoded current page and keyboard navigation and editor return usable with a pending $pending from $entry',
    async ({ entry, pending }) => {
      vi.useFakeTimers();
      const { value, set, positions } = threePageReview();
      value.position = positions[1];
      const boundary = service(confirmed(value));
      const later = deferred<DisplayPage | null>();
      const navigation = deferred<DisplayPage | null>();
      let currentImage: HTMLImageElement | undefined;
      let laterImage: HTMLImageElement | undefined;
      let firstPageReads = 0;
      imageOutcomes.set(alternateImage, element => {
        if (!currentImage) currentImage = element;
        else laterImage = element;
      });
      const display = (ordinal: number, imageData = image, text = `Ordered evidence on page ${ordinal}.`) => ({
        ...set.pages[ordinal - 1], evidence: set.key, imageData, text,
      });
      vi.mocked(boundary.readPage).mockImplementation(async (saved, position) => {
        expect(saved).toEqual(binding);
        expect(position).toEqual(positions[position.page.ordinal - 1]);
        switch (position.page.ordinal) {
          case 1: return ++firstPageReads === 1 ? display(1) : navigation.promise;
          case 2: return display(2, alternateImage);
          default: return pending === 'native page reply' ? later.promise : display(3, alternateImage);
        }
      });
      vi.mocked(boundary.savePosition).mockImplementation(async (_, position, order) => {
        value.position = position;
        value.positionRevision = order.revision;
        return { outcome: 'saved', position, order };
      });
      const app = mount(entry, boundary);
      await flush();
      expect(app.root.querySelector('pre')?.textContent).toBe('Ordered evidence on page 2.');
      const previous = app.control('previous')!;
      previous.focus();
      expect(document.activeElement).toBe(previous);
      expect.soft(previous.getAttribute('aria-disabled')).toBe('true');
      expect.soft(app.control('next')?.getAttribute('aria-disabled')).toBe('true');
      expect.soft(app.status()).toContain('Checking the image on page 2');
      press(app, 'previous', ' ');
      expect(vi.mocked(boundary.readPage).mock.calls).toEqual([positions[1], positions[0], positions[2]]
        .map(position => [binding, position]));
      completeImageLoad(currentImage!);
      await flush();

      expect.soft(app.root.querySelector('img')).toBe(currentImage);
      expect.soft(app.status()).toContain('Page 2 of 3. Page image shown.');
      expect.soft(app.root.querySelector('[role="progressbar"]')?.getAttribute('aria-valuenow')).toBe('2');
      expect.soft(app.root.querySelector('[role="progressbar"]')?.getAttribute('aria-valuemax')).toBe('3');
      expect.soft(app.root.textContent).toContain('Historical checks.');
      expect(app.control('reviewed')).toBeNull();
      expect(document.activeElement).toBe(app.control('previous'));
      expect(boundary.readPage).toHaveBeenCalledWith(binding, positions[2]);
      expectDecisionEffects(boundary, 0, 0, 0);

      press(app, 'editor', ' ');
      await flush();
      expect.soft(boundary.returnToEditor).toHaveBeenCalledExactlyOnceWith(binding.opportunity);
      expect.soft(app.status()).toContain('The original opportunity is unavailable in the editor.');
      expect(document.activeElement).toBe(app.control('editor'));
      const callsBefore = vi.mocked(boundary.readPage).mock.calls.length;
      press(app, 'previous', ' ');
      await flush();
      expect.soft(vi.mocked(boundary.readPage).mock.calls.slice(callsBefore)).toEqual([[binding, positions[0]]]);
      expect.soft(app.root.querySelector('img')).toBe(currentImage);
      expect(boundary.savePosition).not.toHaveBeenCalled();
      navigation.resolve(display(1, image, 'Ordered text of the deliberately selected first page.'));
      await flush();
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
      expect.soft(app.root.querySelector('pre')?.textContent).toBe('Ordered text of the deliberately selected first page.');
      expect.soft(document.activeElement).toBe(app.control('next'));
      expect.soft(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[0], positionOrder('page-inspection', 1));
      expect(app.control('reviewed')).toBeNull();
      expect(boundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(boundary.recordCheck).not.toHaveBeenCalled();
      expect(boundary.decide).not.toHaveBeenCalled();
      expect(boundary.checkDecision).not.toHaveBeenCalled();
      expect(boundary.admit).not.toHaveBeenCalled();
      expect(boundary.continueAdmission).not.toHaveBeenCalled();

      press(app, 'back', ' ');
      expect(app.back).toHaveBeenCalledOnce();
      expect(document.activeElement).toBe(app.origin);
      if (laterImage) completeImageLoad(laterImage);
      else later.resolve(display(3));
      await flush();
      expect(app.root.querySelector('img')).toBeNull();
      expect(document.activeElement).toBe(app.origin);

      const reopened = service(confirmed(value));
      vi.mocked(reopened.readPage).mockImplementation(async (_, position) => display(position.page.ordinal));
      const cold = mount(entry, reopened);
      await flush();
      expect(reopened.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(vi.mocked(reopened.readPage).mock.calls).toEqual(positions.map(position => [binding, position]));
      expect(cold.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
      expect(document.activeElement).toBe(cold.root.querySelector('h1'));
      expect(cold.control('reviewed')).not.toBeNull();
      expectDecisionEffects(reopened, 0, 0, 0);
    },
  );

  it.each([editor, history])(
    'bounds multiple silent images and a missing native reply while showing the qualified saved page from %s',
    async entry => {
      vi.useFakeTimers();
      const { value, set, positions } = threePageReview();
      set.pages.push({ ...set.pages[2], key: { ordinal: 4, imageDigest: hash('c'), textDigest: hash('d') } });
      positions.push({ page: set.pages[3].key, evidence: set.key });
      value.position = positions[0];
      value.checks = checked(set);
      const boundary = service(confirmed(value));
      const missing = deferred<DisplayPage | null>();
      const silent: HTMLImageElement[] = [];
      let recovered = false;
      const display = (ordinal: number) => ({
        ...set.pages[ordinal - 1], evidence: set.key,
        imageData: !recovered && [2, 4].includes(ordinal) ? alternateImage : image,
        text: `Independently retained text for page ${ordinal}.`,
      });
      imageOutcomes.set(alternateImage, element => { silent.push(element); });
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) =>
        !recovered && position.page.ordinal === 3 ? missing.promise : display(position.page.ordinal));
      const app = mount(entry, boundary);
      await flush();
      expect.soft(vi.mocked(boundary.readPage).mock.calls).toEqual(positions.map(position => [binding, position]));
      expect.soft(silent).toHaveLength(2);
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 4');
      expect(app.root.querySelector('pre')?.textContent).toBe('Independently retained text for page 1.');
      expect(app.control('reviewed')).toBeNull();
      await vi.advanceTimersByTimeAsync(5_000);
      expect.soft(app.status()).toContain('Page 2 image did not finish loading.');
      expect.soft(app.status()).toContain('Page 3 evidence read did not return.');
      expect.soft(app.status()).toContain('Page 4 image did not finish loading.');
      expect.soft(app.root.querySelector('[role="progressbar"]')).toBeNull();
      expect.soft(unavailableText(app, 2)?.textContent).toContain('Independently retained text for page 2.');
      expect.soft(unavailableText(app, 3)).toBeNull();
      expect.soft(unavailableText(app, 4)?.textContent).toContain('Independently retained text for page 4.');
      expect(app.control('reviewed')).toBeNull();
      const settled = app.status();
      for (const element of silent) completeImageLoad(element);
      missing.resolve(display(3));
      await flush();
      expect(app.status()).toBe(settled);
      expect(app.control('reviewed')).toBeNull();
      expectDecisionEffects(boundary, 0, 0, 0);

      recovered = true;
      press(app, 'check', ' ');
      await flush();
      expect.soft(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect.soft(vi.mocked(boundary.readPage).mock.calls.slice(-4)).toEqual(positions.map(position => [binding, position]));
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 4');
      expect.soft(app.control('reviewed')).not.toBeNull();
      expect(document.activeElement).toBe(app.control('check'));
      expectDecisionEffects(boundary, 0, 0, 0);
    },
  );

  it.each([editor, history])(
    'checks a changed page set and selects its pending target by keyboard without inheriting earlier visual credit from %s',
    async entry => {
      const { value, set, positions } = threePageReview();
      value.position = positions[1];
      const boundary = service(confirmed(value));
      const newerSet = { ...set, key: { ...set.key, pageSetDigest: hash('c') } };
      const newerPositions = newerSet.pages.map(({ key: page }) => ({ page, evidence: newerSet.key }));
      const newer = { ...value, pages: newerSet, position: newerPositions[1] };
      const reply = deferred<AdmissionReadback>();
      const target = deferred<DisplayPage | null>();
      const display = (position: ResumePosition) => ({
        ...set.pages[position.page.ordinal - 1], evidence: position.evidence, imageData: image,
        text: `${position.evidence.pageSetDigest === set.key.pageSetDigest ? 'Earlier' : 'Replacement'} text on page ${position.page.ordinal}.`,
      });
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) =>
        position.evidence.pageSetDigest === newerSet.key.pageSetDigest && position.page.ordinal === 3
          ? target.promise : display(position));
      const app = mount(entry, boundary);
      await flush();
      expect(app.control('reviewed')).not.toBeNull();
      const earlier = app.root.querySelector('img');
      expect(earlier?.alt).toBe('Saved CV page 2 of 3');
      vi.mocked(boundary.check).mockReturnValueOnce(reply.promise);
      press(app, 'check', ' ');
      expect(app.status()).toContain('Reading saved inspection');
      expect(app.control('next')?.getAttribute('aria-disabled')).toBe('true');
      press(app, 'next', ' ');
      expect(boundary.readPage).toHaveBeenCalledTimes(3);
      expect(document.activeElement).toBe(app.control('next'));

      reply.resolve(confirmed(newer));
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(vi.mocked(boundary.readPage).mock.calls.slice(3)).toEqual([
        [binding, newerPositions[1]], [binding, newerPositions[0]], [binding, newerPositions[2]],
      ]);
      const current = app.root.querySelector('img');
      expect(current?.alt).toBe('Saved CV page 2 of 3');
      expect(current).not.toBe(earlier);
      expect(app.root.querySelector('pre')?.textContent).toBe('Replacement text on page 2.');
      expect(app.control('reviewed')).toBeNull();
      expect(app.root.textContent).toContain('Historical checks.');
      expect(document.activeElement).toBe(app.control('next'));

      press(app, 'next', ' ');
      await flush();
      expect(app.control('next')?.getAttribute('aria-disabled')).toBe('true');
      expect(document.activeElement).toBe(app.control('next'));
      expect(app.root.querySelector('img')).toBe(current);
      expect(boundary.readPage).toHaveBeenCalledTimes(6);
      expectDecisionEffects(boundary, 0, 0, 0);

      target.resolve(display(newerPositions[2]));
      await flush();
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, newerPositions[2], positionOrder('page-inspection', 1));
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect(app.root.querySelector('pre')?.textContent).toBe('Replacement text on page 3.');
      expect(document.activeElement).toBe(app.control('previous'));
      expect(app.status()).toContain('Page 3 of 3. Page image shown.');
      expect(app.status()).not.toContain('Checking page evidence');
      expect(app.control('reviewed')).not.toBeNull();
      expectDecisionEffects(boundary, 1, 0, 0);
    },
  );

  it.each([editor, history])(
    'bounds a missing foreground native page reply, restores a keyboard fallback and retires a late exact image from %s',
    async entry => {
      vi.useFakeTimers();
      const { value, set, positions } = threePageReview();
      value.position = positions[1];
      const boundary = service(confirmed(value));
      const held = deferred<DisplayPage | null>();
      const display = (ordinal: number) => ({
        ...set.pages[ordinal - 1], evidence: set.key, imageData: image, text: `Exact fallback text for page ${ordinal}.`,
      });
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => display(position.page.ordinal))
        .mockReturnValueOnce(held.promise);
      const app = mount(entry, boundary);
      await flush();
      expect(vi.mocked(boundary.readPage).mock.calls).toEqual([positions[1], positions[0], positions[2]]
        .map(position => [binding, position]));
      expect(app.root.querySelector('img')).toBeNull();
      expect.soft(app.status()).toContain('Reading evidence for page 2');
      await vi.advanceTimersByTimeAsync(5_000);
      expect.soft(app.status()).toContain('Page 2 evidence read did not return.');
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
      expect.soft(app.root.querySelector('pre')?.textContent).toBe('Exact fallback text for page 1.');
      expect(app.control('reviewed')).toBeNull();
      expect(document.activeElement).toBe(app.root.querySelector('h1'));
      const status = app.status();
      held.resolve(display(2));
      await flush();
      expect(app.status()).toBe(status);
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
      expectDecisionEffects(boundary, 0, 0, 0);

      press(app, 'check', ' ');
      await flush();
      expect.soft(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect.soft(boundary.readPage).toHaveBeenLastCalledWith(binding, positions[1]);
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 3');
      expect.soft(app.control('reviewed')).not.toBeNull();
      expect(document.activeElement).toBe(app.control('check'));
      expectDecisionEffects(boundary, 0, 0, 0);
    },
  );

  it.each([editor, history].flatMap(entry => [
    { entry, axis: 'width', source: narrowImage, width: 899, height: 1200 },
    { entry, axis: 'height', source: shortImage, width: 900, height: 1199 },
  ]))('holds a loaded page with mismatched intrinsic $axis and credits an exact-size recovery from $entry',
    async ({ entry, source, width, height }) => {
      const value = readyAttempt();
      const set = value.pages!;
      value.checks = checked(set);
      const boundary = service(confirmed(value));
      const first = { page: set.pages[0].key, evidence: set.key };
      const ordered = 'Verified ordered text on the first synthetic page.';
      let recovered = false;
      let candidate: HTMLImageElement | undefined;
      imageOutcomes.set(source, element => { candidate = element; });
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => ({
        ...set.pages[position.page.ordinal - 1], evidence: set.key,
        imageData: position.page.ordinal === 1 && !recovered ? source : image,
        text: position.page.ordinal === 1 ? ordered : lastPassage,
      }));
      const app = mount(entry, boundary);
      await flush();
      expect(boundary.readPage).toHaveBeenNthCalledWith(1, binding, first);
      expect(candidate).toBeDefined();
      expect(app.control('reviewed')).toBeNull();
      // Matching layout attributes must never stand in for the decoded size.
      candidate!.width = 900;
      candidate!.height = 1200;
      completeImageLoad(candidate!, width, height);
      await flush();
      expect.soft(app.status()).toContain(`Page 1 image dimensions are ${width} × ${height}. Expected 900 × 1200.`);
      expect.soft(app.root.contains(candidate!)).toBe(false);
      expect.soft(app.root.textContent).toContain(ordered);
      expect.soft(app.root.textContent).toContain('Historical checks.');
      expect.soft(app.root.textContent).not.toContain('Pages ready for review');
      expect.soft(app.control('reviewed')).toBeNull();

      recovered = true;
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      const exact = app.root.querySelector('img')!;
      expect(exact.alt).toBe('Saved CV page 1 of 2');
      expect([exact.naturalWidth, exact.naturalHeight]).toEqual([900, 1200]);
      expect(app.root.textContent).toContain('Pages ready for review');
      expect(app.control('reviewed')).not.toBeNull();
      expectDecisionEffects(boundary, 0, 0, 0);
    },
  );

  it.each(directions)('keeps a skipped browser-only page failure held after position save from %s and cold open from %s',
    async (origin, entry) => {
      const { value, set, positions } = threePageReview();
      const seenFailures = vi.fn((element: HTMLImageElement) => element.dispatchEvent(new Event('error')));
      let fails = false;
      imageOutcomes.set(alternateImage, element => {
        if (fails) seenFailures(element);
        else completeImageLoad(element);
      });
      const supplyPages: InspectionService['readPage'] = async (_, position) => {
        expect(position).toEqual(positions[position.page.ordinal - 1]);
        const ordinal = position.page.ordinal;
        return { ...set.pages[ordinal - 1], evidence: set.key, imageData: ordinal === 2 ? alternateImage : image,
          text: `Verified ordered text for page ${ordinal}.` };
      };
      const boundary = service(confirmed(value));
      vi.mocked(boundary.readPage).mockImplementation(supplyPages);
      vi.mocked(boundary.savePosition).mockImplementation(async (_, position, order) => {
        value.position = position;
        value.positionRevision = order.revision;
        return { outcome: 'saved', position, order };
      });
      const warm = mount(origin, boundary);
      await flush();
      expect(warm.control('reviewed')).not.toBeNull();
      fails = true;
      press(warm, 'next', ' ');
      await flush();
      expect(seenFailures).toHaveBeenCalledTimes(1);
      expect(warm.status()).toContain('Page 2 image could not be displayed.');
      expect(warm.status()).toContain('Page 3 of 3. Page image shown.');
      expect(warm.control('reviewed')).toBeNull();
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[2], positionOrder('page-inspection', 1));
      expectDecisionEffects(boundary, 1, 0, 0);
      warm.view.dispose();

      const coldBoundary = service(confirmed(value));
      vi.mocked(coldBoundary.readPage).mockImplementation(supplyPages);
      const cold = mount(entry, coldBoundary);
      await flush();
      expect(coldBoundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(document.activeElement).toBe(cold.root.querySelector('h1'));
      expect(cold.status()).toContain('Page 3 of 3. Page image shown.');
      expect.soft(coldBoundary.readPage).toHaveBeenCalledWith(binding, positions[1]);
      expect.soft(seenFailures).toHaveBeenCalledTimes(2);
      expect.soft(cold.status()).toContain('Page 2 image could not be displayed.');
      expect.soft(cold.root.textContent).toContain('Historical checks.');
      expect.soft(cold.root.textContent).not.toContain('Pages ready for review');
      expect.soft(cold.control('reviewed')).toBeNull();
      expect.soft(unavailableText(cold)?.textContent).toContain('Verified ordered text for page 2.');

      fails = false;
      press(cold, 'check', ' ');
      await flush();
      expect(coldBoundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(cold.status()).toContain('Page 3 of 3. Page image shown.');
      expect(cold.root.textContent).toContain('Pages ready for review');
      expect(cold.control('reviewed')).not.toBeNull();
      expectDecisionEffects(coldBoundary, 0, 0, 0);
    },
  );

  it.each([editor, history].flatMap(entry => ['cold open', 'passive Check'].map(trigger => ({ entry, trigger }))))(
    'settles a silent browser image during $trigger, keeps ordered text and ignores its late load from $entry',
    async ({ entry, trigger }) => {
      vi.useFakeTimers();
      const { value, set, positions } = threePageReview();
      const boundary = service(confirmed(value));
      vi.mocked(boundary.savePosition).mockResolvedValue({ outcome: 'refused', reason: 'evidence_unconfirmed' });
      let silent: HTMLImageElement | undefined;
      let recovered = trigger === 'passive Check';
      imageOutcomes.set(alternateImage, element => {
        if (recovered) completeImageLoad(element);
        else silent = element;
      });
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => ({
        ...set.pages[position.page.ordinal - 1], evidence: set.key,
        imageData: position.page.ordinal === 1 ? alternateImage : image,
        text: `Verified text survives the silent image on page ${position.page.ordinal}.`,
      }));
      const app = mount(entry, boundary);
      await flush();
      if (trigger === 'passive Check') {
        expect(app.control('reviewed')).not.toBeNull();
        recovered = false;
        press(app, 'check', ' ');
        await flush();
      }
      expect(silent).toBeDefined();
      expect(app.control('reviewed')).toBeNull();
      if (trigger === 'cold open') {
        expect.soft(app.root.textContent).toContain('Verified text survives the silent image on page 1.');
      }
      await vi.advanceTimersByTimeAsync(30_000);
      expect.soft(app.status()).toContain('Page 1 image did not finish loading.');
      expect.soft(app.status()).toContain('Page 2 of 3. Page image shown.');
      expect.soft(app.root.textContent).toContain('Verified text survives the silent image on page 1.');
      expect.soft(app.root.textContent).toContain('Historical checks.');
      expect.soft(app.control('reviewed')).toBeNull();
      const status = app.status();
      const heldView = app.root.querySelector('img');
      completeImageLoad(silent!);
      await flush();
      expect.soft(app.status()).toBe(status);
      expect.soft(app.root.querySelector('img')).toBe(heldView);
      expect.soft(app.control('reviewed')).toBeNull();

      if (app.control('next')?.disabled === false) {
        press(app, 'next', ' ');
        await flush();
      }
      expect.soft(app.status()).toContain('Page 3 of 3. Page image shown.');
      expect.soft(app.status()).toContain('The last viewed page position could not be confirmed.');
      expect.soft(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[2], positionOrder('page-inspection', 1));
      expect.soft(app.control('reviewed')).toBeNull();
      recovered = true;
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(app.status()).toContain('Page 1 of 3. Page image shown.');
      expect(app.control('reviewed')).not.toBeNull();
      expectDecisionEffects(boundary, 1, 0, 0);
    },
  );

  it.each([editor, history].flatMap(entry => ['refused', 'wrong position', 'saved', 'superseded'].map(result => ({ entry, result }))))(
    'keeps attributable keyboard disclosure focus across a $result delayed position result from $entry',
    async ({ entry, result }) => {
      const { value, set, positions } = threePageReview();
      const boundary = service(confirmed(value));
      const positionReply = deferred<Awaited<ReturnType<InspectionService['savePosition']>>>();
      vi.mocked(boundary.savePosition).mockReturnValueOnce(positionReply.promise);
      let unavailable = false;
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => {
        const ordinal = position.page.ordinal;
        return { ...set.pages[ordinal - 1], evidence: position.evidence,
          imageData: unavailable && ordinal === 2 ? null : image,
          text: `Ordered page ${ordinal} from evidence ${position.evidence.pageSetDigest}.` };
      });
      const app = mount(entry, boundary);
      await flush();
      unavailable = true;
      press(app, 'next', ' ');
      await flush();
      expect(app.status()).toContain('Page 3 of 3. Page image shown.');
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[2], positionOrder('page-inspection', 1));
      const opened = openUnavailableText(app);
      expect(opened.querySelector('pre')?.textContent).toBe(`Ordered page 2 from evidence ${set.key.pageSetDigest}.`);
      if (result === 'superseded') {
        const replacement = { ...set, key: { ...set.key, pageSetDigest: hash('a') } };
        const checkReply = deferred<AdmissionReadback>();
        vi.mocked(boundary.check).mockReturnValueOnce(checkReply.promise);
        press(app, 'check', ' ');
        opened.querySelector('summary')!.focus();
        checkReply.resolve(confirmed({ ...value, pages: replacement, position: { ...positions[2], evidence: replacement.key } }));
        await flush();
        expect(app.status()).toContain('Page 3 of 3. Page image shown.');
        expect(unavailableText(app)?.open).toBe(false);
        expect(document.activeElement).toBe(app.control('check'));
      }

      const [, , order] = vi.mocked(boundary.savePosition).mock.calls[0];
      positionReply.resolve(result === 'saved' ? { outcome: 'saved', position: positions[2], order }
        : result === 'wrong position' ? { outcome: 'saved', position: positions[0], order }
          : { outcome: 'refused', reason: 'evidence_unconfirmed' });
      await flush();
      if (result === 'superseded') {
        expect(unavailableText(app)?.open).toBe(false);
        expect(document.activeElement).toBe(app.control('check'));
        expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      } else {
        const text = unavailableText(app);
        expect.soft(text?.open).toBe(true);
        expect.soft(document.activeElement).toBe(text?.querySelector('summary'));
        expect(text?.querySelector('pre')?.textContent).toBe(`Ordered page 2 from evidence ${set.key.pageSetDigest}.`);
        expect(boundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      }
      if (result === 'refused' || result === 'wrong position') {
        expect(app.status()).toContain('page position could not be confirmed');
      } else {
        expect(app.status()).not.toContain('page position could not be confirmed');
      }
      expectDecisionEffects(boundary, 1, 0, 0);
    },
  );

  it.each([editor, history].flatMap(entry => [false, true].map(recovered => ({ entry, recovered }))))(
    'restores keyboard focus after passive Check redisplays unavailable-page text from $entry (page recovered: $recovered)',
    async ({ entry, recovered }) => {
      const { value, set, positions } = threePageReview();
      const boundary = service(confirmed(value));
      let unavailable = false;
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => {
        const ordinal = position.page.ordinal;
        return { ...set.pages[ordinal - 1], evidence: set.key, imageData: unavailable && ordinal === 2 ? null : image,
          text: `Ordered text for page ${ordinal} during passive Check.` };
      });
      vi.mocked(boundary.savePosition).mockImplementation(async (_, position, order) => {
        value.position = position;
        value.positionRevision = order.revision;
        return { outcome: 'saved', position, order };
      });
      const app = mount(entry, boundary);
      await flush();
      unavailable = true;
      press(app, 'next', ' ');
      await flush();
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[2], positionOrder('page-inspection', 1));
      const reply = deferred<AdmissionReadback>();
      vi.mocked(boundary.check).mockReturnValueOnce(reply.promise);
      press(app, 'check', ' ');
      openUnavailableText(app);
      unavailable = !recovered;
      reply.resolve(confirmed(value));
      await flush();

      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(app.status()).toContain('Page 3 of 3. Page image shown.');
      const text = unavailableText(app);
      if (recovered) {
        expect(text).toBeNull();
        expect(document.activeElement).toBe(app.control('check'));
        expect(app.control('reviewed')).not.toBeNull();
      } else {
        expect.soft(text?.open).toBe(true);
        expect.soft(document.activeElement).toBe(text?.querySelector('summary'));
        expect(text?.querySelector('pre')?.textContent).toBe('Ordered text for page 2 during passive Check.');
        expect(app.control('reviewed')).toBeNull();
      }
      expectDecisionEffects(boundary, 1, 0, 0);
    },
  );

  it.each([editor, history])('keeps the typed concern readable and submission held after a same-evidence image error from %s',
    async entry => {
      const value = readyAttempt();
      const set = value.pages!;
      value.checks = checked(set);
      const boundary = service(confirmed(value));
      let unavailable = false;
      imageOutcomes.set(alternateImage, element => {
        if (unavailable) element.dispatchEvent(new Event('error'));
        else completeImageLoad(element);
      });
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => ({
        ...set.pages[position.page.ordinal - 1], evidence: set.key,
        imageData: position.page.ordinal === 1 ? alternateImage : image, text: lastPassage,
      }));
      const app = mount(entry, boundary);
      await flush();
      typeConcern(app);
      const staleForm = concernField(app, 'reason')!.form!;
      unavailable = true;
      press(app, 'check', ' ');
      await flush();
      expect(app.status()).toContain('Page 1 image could not be displayed.');
      expect.soft(app.status()).toContain('Check the page evidence before recording the concern.');
      const retained = app.root.querySelector('[aria-label="Unsubmitted concern draft for page 1"]');
      expect.soft([...retained?.querySelectorAll('p') ?? []].map(node => node.textContent)).toEqual([concernReason, concernRecovery]);
      expect(app.control('save-incomplete')).toBeNull();
      expect(app.control('reviewed')).toBeNull();
      staleForm.dispatchEvent(new Event('submit', { cancelable: true }));
      expectDecisionEffects(boundary, 0, 0, 0);

      unavailable = false;
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(concernField(app, 'reason')?.value).toBe(concernReason);
      expect(concernField(app, 'recovery')?.value).toBe(concernRecovery);
      press(app, 'withdraw-concern', ' ');
      expect(app.control('reviewed')).not.toBeNull();
      expectDecisionEffects(boundary, 0, 0, 0);
    },
  );

  const concernPages = [editor, history].flatMap(entry => [1, 2].map(page => ({ entry, page })));

  it.each(concernPages)(
    'holds reviewed with a typed page 1 concern while displaying page $page from $entry',
    async ({ entry, page }) => {
      const value = readyAttempt();
      value.checks = checked(value.pages!);
      value.settlementRevision = 12;
      const boundary = service(confirmed(value));
      vi.mocked(boundary.decide).mockImplementation(async submitted => committedDecision(value, submitted));
      const app = mount(entry, boundary, 'clean-review-decision');
      await flush();
      const previouslyEligible = app.control('reviewed')!;
      expect(previouslyEligible).not.toBeNull();
      typeConcern(app);
      if (page === 2) {
        press(app, 'next');
        await flush();
        expect(app.status()).toContain('Concern draft kept for page 1.');
      }

      expect.soft(app.control('reviewed')).toBeNull();
      if (app.control('reviewed')) press(app, 'reviewed', ' ');
      else previouslyEligible.click();
      await flush();
      expect.soft(boundary.decide).not.toHaveBeenCalled();
      expect.soft(app.root.textContent).not.toContain('reviewed all 2 actual pages');
      if (page === 2) {
        expect.soft(app.root.textContent).toContain('Concern draft kept for page 1.');
        press(app, 'previous', ' ');
        await flush();
      }
      expect.soft(concernField(app, 'reason')?.value).toBe(concernReason);
      expect.soft(concernField(app, 'recovery')?.value).toBe(concernRecovery);
      expectDecisionEffects(boundary, page === 2 ? 2 : 0, 0, 0);
    },
  );

  it.each(concernPages)(
    'explicitly withdraws a page 1 draft from page $page and then records a clean review from $entry',
    async ({ entry, page }) => {
      const value = readyAttempt();
      const set = value.pages!;
      value.checks = checked(set);
      value.settlementRevision = 12;
      const boundary = service(confirmed(value));
      vi.mocked(boundary.decide).mockImplementation(async submitted => committedDecision(value, submitted));
      const app = mount(entry, boundary, 'review-after-withdrawal');
      await flush();
      expect(app.control('reviewed')).not.toBeNull();
      press(app, 'incomplete', ' ');
      expect(app.control('reviewed')).not.toBeNull();
      const field = concernField(app, page === 1 ? 'reason' : 'recovery')!;
      field.focus();
      field.value = page === 1 ? concernReason : concernRecovery;
      field.dispatchEvent(new Event('input'));
      expect(document.activeElement).toBe(field);
      const staleForm = field.form!;
      if (page === 2) {
        press(app, 'next', ' ');
        await flush();
        expect(app.status()).toContain('Concern draft kept for page 1.');
      }

      expect(app.control('reviewed')).toBeNull();
      expect(app.control('withdraw-concern')?.textContent).toBe('Withdraw concern draft for page 1');
      press(app, 'withdraw-concern', ' ');
      expect(app.status()).toContain('You withdrew the concern draft for page 1.');
      expect(document.activeElement).toBe(app.control('reviewed'));
      expect(concernField(app, 'reason')).toBeNull();
      expect(concernField(app, 'recovery')).toBeNull();
      staleForm.dispatchEvent(new Event('submit', { cancelable: true }));
      expectDecisionEffects(boundary, page - 1, 0, 0);

      press(app, 'reviewed');
      await flush();
      expect(boundary.decide).toHaveBeenCalledExactlyOnceWith({
        operationId: 'review-after-withdrawal', binding, evidence: set.key, settlementRevision: 12,
        disposition: { kind: 'reviewed' },
      });
      expect(app.status()).toContain(`Synthetic reviewer reviewed all 2 actual pages of version ${binding.fileVersionId}.`);
      expect(app.root.textContent).toContain(reviewer.time);
      expectDecisionEffects(boundary, page - 1, 1, 0);
    },
  );

  it.each(concernPages)(
    'keeps the original concern readable after a different Reviewed operation closes its page form on page $page from $entry',
    async ({ entry, page }) => {
      const value = readyAttempt();
      const set = value.pages!;
      value.checks = checked(set);
      value.settlementRevision = 12;
      const other: DecisionRequest = { operationId: 'other-reviewed-operation', binding, evidence: set.key,
        settlementRevision: 12, disposition: { kind: 'reviewed' } };
      const settled = committedDecision(value, other);
      const boundary = service(confirmed(value));
      const app = mount(entry, boundary);
      await flush();
      const staleReviewed = app.control('reviewed')!;
      typeConcern(app);
      const staleForm = concernField(app, 'reason')!.form!;
      const position = { page: set.pages[page - 1].key, evidence: set.key };
      vi.mocked(boundary.check).mockResolvedValueOnce(confirmed({ ...value, position, pendingDecision: other }));
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(boundary.readPage).toHaveBeenLastCalledWith(binding, position);
      expect(app.root.querySelector('img')?.alt).toBe(`Saved CV page ${page} of 2`);
      expect(boundary.checkDecision).not.toHaveBeenCalled();
      vi.mocked(boundary.checkDecision).mockResolvedValueOnce(settled);
      press(app, 'check-decision', ' ');
      await flush();
      expect(boundary.checkDecision).toHaveBeenCalledExactlyOnceWith(other);
      const reviewed = `${reviewer.name} reviewed all 2 actual pages of version ${binding.fileVersionId}. ${reviewer.time}`;
      expect(app.status()).toContain(reviewed);
      const assertDraft = () => {
        expect.soft(app.status()).toContain('The draft cannot be filed on this inspection.');
        expect.soft(app.status()).not.toContain('Return to that page to finish it.');
        const draft = app.root.querySelector('[aria-label="Unsubmitted concern draft for page 1"]');
        expect.soft(draft?.textContent).toContain(concernReason);
        expect.soft(draft?.textContent).toContain(concernRecovery);
        expect.soft(app.root.textContent).toContain(other.operationId);
        expect(app.root.textContent).toContain(reviewed);
        expect(app.control('incomplete')).toBeNull();
        expect(app.control('reviewed')).toBeNull();
      };
      assertDraft();
      expectDecisionEffects(boundary, 0, 0, 1);
      if (page === 2) {
        press(app, 'previous', ' ');
        await flush();
        expect(boundary.readPage).toHaveBeenLastCalledWith(binding, { page: set.pages[0].key, evidence: set.key });
        expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 2');
        assertDraft();
      }
      staleForm.dispatchEvent(new Event('submit', { cancelable: true }));
      staleReviewed.click();
      press(app, 'withdraw-concern', ' ');
      expect(app.status()).toContain('You withdrew the concern draft for page 1.');
      expect(app.root.textContent).not.toContain(concernReason);
      expect(app.root.textContent).toContain(reviewed);
      expect(app.control('incomplete')).toBeNull();
      expectDecisionEffects(boundary, page - 1, 0, 1);
    },
  );

  it.each([editor, history])(
    'restores the same bound concern form after exact terminal refusal and records only a deliberately submitted fresh decision from %s',
    async entry => {
      const value = readyAttempt();
      const set = value.pages!;
      const position = { page: set.pages[0].key, evidence: set.key };
      const boundary = service(confirmed(value));
      const app = mount(entry, boundary, 'first-concern', 'first-decision', 'fresh-concern', 'fresh-decision');
      await flush();
      typeConcern(app);
      press(app, 'save-incomplete', ' ');
      await flush();
      const original = vi.mocked(boundary.decide).mock.calls[0][0];
      vi.mocked(boundary.checkDecision).mockResolvedValueOnce({ outcome: 'refused', request: original, reason: 'revision_changed' });
      press(app, 'check-decision', ' ');
      await flush();
      expect(boundary.checkDecision).toHaveBeenCalledExactlyOnceWith(original);
      expect(app.status()).toContain('Page checks or findings changed before the decision settled.');
      expect(app.control('save-incomplete')).toBeNull();
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(boundary.readPage).toHaveBeenLastCalledWith(binding, position);
      expect(concernField(app, 'reason')?.value).toBe(concernReason);
      expect(concernField(app, 'recovery')?.value).toBe(concernRecovery);
      expectDecisionEffects(boundary, 0, 1, 1);

      vi.mocked(boundary.decide).mockImplementationOnce(async submitted => committedDecision(value, submitted));
      press(app, 'save-incomplete', ' ');
      await flush();
      const fresh = vi.mocked(boundary.decide).mock.calls[1][0];
      expect(fresh).toEqual({ ...original, operationId: 'fresh-decision', disposition: {
        kind: 'incomplete', finding: {
          id: 'fresh-concern', checkName: 'Review concern', state: 'problem', reason: concernReason,
          recovery: concernRecovery, expectedPassages: [], location: { kind: 'page', page: position.page } },
      } });
      expect(app.status()).toContain('Incomplete review recorded.');
      expect(app.control('withdraw-concern')).toBeNull();
      expectDecisionEffects(boundary, 0, 2, 1);
    },
  );

  it.each(concernPages)(
    'keeps the typed page 1 concern after Check settles a different decision while displaying page $page from $entry',
    async ({ entry, page }) => {
      const value = readyAttempt();
      const set = value.pages!;
      value.checks = checked(set);
      value.settlementRevision = 12;
      const boundary = service(confirmed(value));
      const other = otherPageDecision(value);
      const settled = committedDecision(value, other);
      vi.mocked(boundary.checkDecision).mockResolvedValueOnce(settled);
      const app = mount(entry, boundary, 'original-concern', 'original-incomplete-review');
      await flush();
      typeConcern(app);
      const position = { page: set.pages[page - 1].key, evidence: set.key };
      vi.mocked(boundary.check).mockResolvedValueOnce(confirmed({ ...value, position, pendingDecision: other }));
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(boundary.readPage).toHaveBeenLastCalledWith(binding, position);
      expect(boundary.checkDecision).not.toHaveBeenCalled();
      expect(app.control('reviewed')).toBeNull();
      expect(app.control('save-incomplete')).toBeNull();
      if (page === 2) expect(app.status()).toContain('Concern draft kept for page 1.');
      press(app, 'check-decision', ' ');
      await flush();
      expect(boundary.checkDecision).toHaveBeenCalledExactlyOnceWith(other);
      expect(app.root.textContent).toContain('The page-two footer is clipped.');
      expect(app.status()).toContain('Incomplete review recorded.');
      expectDecisionEffects(boundary, 0, 0, 1);
      if (page === 2) {
        expect.soft(app.status()).toContain('Concern draft kept for page 1.');
        press(app, 'previous', ' ');
        await flush();
        expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, { page: set.pages[0].key, evidence: set.key }, positionOrder('page-inspection', 1));
      }
      if (!concernField(app, 'reason')) press(app, 'incomplete', ' ');
      expect.soft(concernField(app, 'reason')?.value).toBe(concernReason);
      expect.soft(concernField(app, 'recovery')?.value).toBe(concernRecovery);

      vi.mocked(boundary.decide).mockImplementation(async submitted =>
        committedDecision({ ...value, findings: settled.decision.findings }, submitted));
      press(app, 'save-incomplete', ' ');
      await flush();
      expect(boundary.decide).toHaveBeenCalledExactlyOnceWith({
        operationId: 'original-incomplete-review', binding, evidence: set.key, settlementRevision: 13,
        disposition: { kind: 'incomplete', finding: {
          id: 'original-concern', checkName: 'Review concern', state: 'problem',
          reason: concernReason, recovery: concernRecovery, expectedPassages: [],
          location: { kind: 'page', page: set.pages[0].key },
        } },
      });
      expect(app.root.textContent).toContain(concernReason);
      expect(app.root.textContent).toContain('The page-two footer is clipped.');
      expect(concernField(app, 'reason')).toBeNull();
      expectDecisionEffects(boundary, page === 2 ? 1 : 0, 1, 1);
    },
  );

  const concernSettlementOrders = [editor, history].flatMap(entry => ['decision reply', 'decision Check']
    .map(first => ({ entry, first })));

  it.each(concernSettlementOrders)(
    'retires the exact submitted concern only when the $first proves its settlement from $entry',
    async ({ entry, first }) => {
      const value = readyAttempt();
      const set = value.pages!;
      value.checks = checked(set);
      value.settlementRevision = 12;
      const boundary = service(confirmed(value));
      const reply = deferred<DecisionReadback>();
      vi.mocked(boundary.decide).mockReturnValueOnce(reply.promise);
      const app = mount(entry, boundary, 'own-concern', 'own-review');
      await flush();
      typeConcern(app);
      press(app, 'save-incomplete', ' ');
      await flush();
      const submitted = vi.mocked(boundary.decide).mock.calls[0][0];
      expect(submitted).toEqual({
        operationId: 'own-review', binding, evidence: set.key, settlementRevision: 12,
        disposition: { kind: 'incomplete', finding: {
          id: 'own-concern', checkName: 'Review concern', state: 'problem',
          reason: concernReason, recovery: concernRecovery, expectedPassages: [],
          location: { kind: 'page', page: set.pages[0].key },
        } },
      });
      expect(app.control('withdraw-concern')).toBeNull();
      expect(app.control('reviewed')).toBeNull();
      const exact = committedDecision(value, submitted);
      if (first === 'decision Check') {
        const substituted = { ...submitted, operationId: 'substituted-review' };
        vi.mocked(boundary.checkDecision).mockResolvedValueOnce(committedDecision(value, substituted))
          .mockResolvedValueOnce(exact);
        press(app, 'check-decision', ' ');
        await flush();
        expect(app.status()).toContain('The review decision is unconfirmed.');
        expect(app.root.textContent).toContain('Concern draft kept for page 1.');
        expect(app.root.textContent).not.toContain(concernReason);
        expect(app.control('reviewed')).toBeNull();
        expect(app.control('withdraw-concern')).toBeNull();
        // An unconfirmed Check has released the view while the submission reply remains outstanding.
        press(app, 'next', ' ');
        await flush();
        expect(app.status()).toContain('Concern draft kept for page 1.');
        press(app, 'check-decision', ' ');
        await flush();
        expect(vi.mocked(boundary.checkDecision).mock.calls).toEqual([[submitted], [submitted]]);
        reply.resolve({ outcome: 'refused', request: submitted, reason: 'revision_changed' });
      } else {
        reply.resolve(exact);
      }
      await flush();
      expect(app.status()).toContain('Incomplete review recorded.');
      expect(app.root.textContent).toContain(concernReason);
      expect(app.root.textContent).toContain(concernRecovery);
      expect(app.root.textContent).not.toContain('Concern draft kept');
      expect(app.control('reviewed')).toBeNull();
      expect(app.control('check-decision')).toBeNull();
      expect(app.control('withdraw-concern')).toBeNull();
      if (first === 'decision Check') {
        expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, { page: set.pages[1].key, evidence: set.key }, positionOrder('page-inspection', 1));
        press(app, 'previous', ' ');
        await flush();
      }
      press(app, 'incomplete', ' ');
      expect(concernField(app, 'reason')?.value).toBe('');
      expect(concernField(app, 'recovery')?.value).toBe('');
      expectDecisionEffects(boundary, first === 'decision Check' ? 2 : 0, 1, first === 'decision Check' ? 2 : 0);
    },
  );

  const changedEvidenceOrders = [editor, history].flatMap(entry => ['other decision', 'changed evidence']
    .map(first => ({ entry, first })));

  it.each(changedEvidenceOrders)(
    'attributes the draft withdrawal to changed evidence when $first is confirmed first from $entry',
    async ({ entry, first }) => {
      const value = readyAttempt();
      const set = value.pages!;
      value.checks = checked(set);
      value.settlementRevision = 12;
      const boundary = service(confirmed(value));
      const other = otherPageDecision(value);
      vi.mocked(boundary.checkDecision).mockResolvedValueOnce(committedDecision(value, other));
      const app = mount(entry, boundary);
      await flush();
      typeConcern(app);
      const staleForm = concernField(app, 'reason')!.form!;
      const laterPosition = { page: set.pages[1].key, evidence: set.key };
      vi.mocked(boundary.check).mockResolvedValueOnce(confirmed({ ...value, position: laterPosition, pendingDecision: other }));
      press(app, 'check', ' ');
      await flush();
      expect(app.status()).toContain('Concern draft kept for page 1.');

      const replacementSet = { ...set, key: { ...set.key, pageSetDigest: hash('c') } };
      const replacement = { ...value, pages: replacementSet, settlementRevision: 14 };
      const readReplacement = async (recheckAll: boolean) => {
        vi.mocked(boundary.check).mockResolvedValueOnce(confirmed(replacement));
        const readsBefore = vi.mocked(boundary.readPage).mock.calls.length;
        press(app, 'check', ' ');
        await flush();
        const readPages = recheckAll ? replacementSet.pages : [replacementSet.pages[0]];
        expect(vi.mocked(boundary.readPage).mock.calls.slice(readsBefore)).toEqual(readPages.map(({ key: page }) =>
          [binding, { page, evidence: replacementSet.key }]));
        expect(app.status()).toContain('The concern draft for page 1 was withdrawn because the evidence changed.');
      };
      if (first === 'changed evidence') await readReplacement(true);
      press(app, 'check-decision', ' ');
      await flush();
      expect(boundary.checkDecision).toHaveBeenCalledExactlyOnceWith(other);
      if (first === 'other decision') {
        expect(app.status()).toContain('Concern draft kept for page 1.');
        await readReplacement(true);
      } else {
        expect(app.status()).toContain('The original decision is confirmed. Check the current inspection');
        expect(app.status()).toContain('The concern draft for page 1 was withdrawn because the evidence changed.');
        expect(app.control('reviewed')).toBeNull();
        await readReplacement(false);
      }
      expect(app.root.textContent).not.toContain('The page-two footer is clipped.');
      expect(app.control('withdraw-concern')).toBeNull();
      expect(app.control('reviewed')).not.toBeNull();
      staleForm.dispatchEvent(new Event('submit', { cancelable: true }));
      press(app, 'incomplete', ' ');
      expect(concernField(app, 'reason')?.value).toBe('');
      expect(concernField(app, 'recovery')?.value).toBe('');
      expectDecisionEffects(boundary, 0, 0, 1);
    },
  );

  const coldFallbacks = [editor, history].flatMap(entry => [
    { entry, second: 'image', first: 'evidence' },
    { entry, second: 'evidence', first: 'image' },
  ] as const);

  it.each(coldFallbacks)(
    'cold fallback carries page 1 $first loss and page 2 $second loss while showing page 3 from $entry',
    async ({ entry, first, second }) => {
      const value = readyAttempt();
      const original = value.pages!;
      const third = { ...original.pages[1], key: { ordinal: 3, imageDigest: hash('a'), textDigest: hash('b') } };
      const set = { ...original, pages: [...original.pages, third] };
      value.pages = set;
      const positions = set.pages.map(({ key: page }) => ({ page, evidence: set.key }));
      value.position = positions[0];
      value.checks = checked(set);
      const boundary = service(confirmed(value));
      let recovered = false;
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => {
        const ordinal = position.page.ordinal;
        const fault = recovered ? null : [first, second][ordinal - 1];
        if (fault === 'evidence') return null;
        return { ...set.pages[ordinal - 1], evidence: set.key, imageData: fault === 'image' ? null : image,
          text: `Ordered text on page ${ordinal}.` };
      });
      const app = mount(entry, boundary);
      await flush();
      expect(boundary.check).toHaveBeenCalledExactlyOnceWith({ kind: 'saved_binding', binding });
      expect(vi.mocked(boundary.readPage).mock.calls).toEqual(positions.map(position => [binding, position]));
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect(app.root.querySelector('pre')?.textContent).toBe('Ordered text on page 3.');
      expect(app.status()).toContain('Page 3 of 3. Page image shown.');
      expect.soft(app.root.textContent).toContain('Historical checks.');
      expect.soft(app.root.textContent).not.toContain('· Completed');
      expect.soft(app.root.textContent).not.toContain('Confirmed for this page evidence.');
      expect(app.root.textContent).toContain('Layout review incomplete');
      expect(app.control('reviewed')).toBeNull();
      expect(app.control('previous')?.disabled).toBe(false);
      expect(app.control('check')).not.toBeNull();
      expect(document.activeElement).toBe(app.root.querySelector('h1'));
      expectDecisionEffects(boundary, 0, 0, 0);
      const visibleMessages = [...app.root.querySelectorAll('p:not([role="status"])')].map(node => node.textContent);
      for (const [ordinal, fault] of [[1, first], [2, second]] as const) {
        const message = `Page ${ordinal} ${fault} is unavailable. Check the inspection to recover.`;
        expect.soft(app.status()).toContain(message);
        expect.soft(visibleMessages).toContain(message);
      }

      recovered = true;
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(vi.mocked(boundary.readPage).mock.calls.slice(3))
        .toEqual([[binding, positions[0]], [binding, positions[1]]]);
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 3');
      expect(app.status()).toContain('Page 1 of 3. Page image shown.');
      expect(app.status()).not.toContain('is unavailable');
      expect(app.root.textContent).not.toContain('Historical checks.');
      expect(app.root.textContent).toContain('Confirmed for this page evidence.');
      expect(app.control('reviewed')).not.toBeNull();
      expectDecisionEffects(boundary, 0, 0, 0);
    },
  );

  it.each([editor, history])(
    'holds visual credit and Reviewed through a browser image error, keeps exact ordered text, and recovers by Check from %s',
    async entry => {
      const value = readyAttempt();
      const set = value.pages!;
      const positions = set.pages.map(({ key: page }) => ({ page, evidence: set.key }));
      value.position = positions[0];
      value.checks = checked(set);
      const boundary = service(confirmed(value));
      const failingImage = 'data:image/png;base64,YnJva2Vu';
      let candidate: HTMLImageElement | undefined;
      imageOutcomes.set(failingImage, element => { candidate = element; });
      let recovered = false;
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => ({
        ...set.pages[position.page.ordinal - 1], evidence: set.key,
        imageData: position.page.ordinal === 1 && !recovered ? failingImage : image,
        text: position.page.ordinal === 1 ? 'Validated text from the failed image page.' : lastPassage,
      }));
      const app = mount(entry, boundary);
      await flush();
      expect(candidate).toBeDefined();
      expect.soft(app.status()).not.toContain('Page image shown.');
      expect.soft(app.root.textContent).not.toContain('Pages ready for review');
      expect.soft(app.control('reviewed')).toBeNull();
      candidate!.dispatchEvent(new Event('error'));
      await flush();
      expect.soft(boundary.readPage).toHaveBeenLastCalledWith(binding, positions[1]);
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 2');
      expect.soft(app.status()).toContain('Page 1 image could not be displayed.');
      expect.soft(app.status()).toContain('Page 2 of 2. Page image shown.');
      expect.soft(app.root.textContent).toContain('Validated text from the failed image page.');
      expect.soft(app.root.textContent).toContain('Historical checks.');
      expect.soft(app.control('reviewed')).toBeNull();
      expectDecisionEffects(boundary, 0, 0, 0);

      recovered = true;
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(boundary.readPage).toHaveBeenLastCalledWith(binding, positions[0]);
      expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 2');
      expect(app.status()).toContain('Page 1 of 2. Page image shown.');
      expect(app.root.textContent).toContain('Confirmed for this page evidence.');
      expect(app.control('reviewed')).not.toBeNull();
      expectDecisionEffects(boundary, 0, 0, 0);
    },
  );

  it.each([editor, history].flatMap(entry => ['evidence', 'image'].map(problem => ({ entry, problem }))))(
    'navigates past middle-page $problem loss in both directions and keeps the checks held until exact recovery from $entry',
    async ({ entry, problem }) => {
      const value = readyAttempt();
      const original = value.pages!;
      const third = { ...original.pages[1], key: { ordinal: 3, imageDigest: hash('a'), textDigest: hash('b') } };
      const set = { ...original, pages: [...original.pages, third] };
      value.pages = set;
      const positions = set.pages.map(({ key: page }) => ({ page, evidence: set.key }));
      value.checks = checked(set).filter(check => check.kind !== 'clipping' || check.page.ordinal !== 1);
      value.position = positions[0];
      const boundary = service(confirmed(value));
      let recovered = true;
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => {
        expect(position.evidence).toEqual(set.key);
        const ordinal = position.page.ordinal;
        if (ordinal === 2 && !recovered && problem === 'evidence') return null;
        return { ...set.pages[ordinal - 1], evidence: set.key, imageData: ordinal === 2 && !recovered ? null : image,
          text: `Ordered text on page ${ordinal}.` };
      });
      vi.mocked(boundary.savePosition).mockImplementation(async (_, position, order) => {
        value.position = position;
        value.positionRevision = order.revision;
        return { outcome: 'saved', position, order };
      });
      const app = mount(entry, boundary);
      await flush();
      const staleCredit = app.control('credit-clipping')!;
      expect(staleCredit).not.toBeNull();
      recovered = false;
      press(app, 'next', ' ');
      await flush();
      expect.soft(app.status()).toContain('Page 3 of 3. Page image shown.');
      expect.soft(app.status()).toContain(`Page 2 ${problem} is unavailable.`);
      expect.soft(app.root.querySelector('img')?.alt).toBe('Saved CV page 3 of 3');
      expect.soft(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, positions[2], positionOrder('page-inspection', 1));
      expect.soft(document.activeElement).toBe(app.control('previous'));
      staleCredit.click();
      expect.soft(boundary.recordCheck).not.toHaveBeenCalled();

      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect.soft(boundary.readPage).toHaveBeenLastCalledWith(binding, positions[1]);
      expect.soft(app.status()).toContain(`Page 2 ${problem} is unavailable.`);
      expect.soft(app.root.textContent).toContain('Historical checks.');
      if (app.control('previous')?.disabled === false) {
        press(app, 'previous', ' ');
        await flush();
      }
      expect.soft(app.status()).toContain('Page 1 of 3. Page image shown.');
      expect.soft(vi.mocked(boundary.savePosition).mock.calls).toEqual([
        [binding, positions[2], positionOrder(value.request.operationId, 1)],
        [binding, positions[0], positionOrder(value.request.operationId, 2)],
      ]);
      expect.soft(app.control('credit-clipping')).toBeNull();
      expect.soft(app.control('reviewed')).toBeNull();

      recovered = true;
      const readsBeforeRecovery = vi.mocked(boundary.readPage).mock.calls.length;
      press(app, 'check', ' ');
      await flush();
      expect.soft(vi.mocked(boundary.readPage).mock.calls.slice(readsBeforeRecovery))
        .toEqual([[binding, positions[0]], [binding, positions[1]]]);
      expect(app.status()).not.toContain('is unavailable');
      expect(app.control('credit-clipping')).not.toBeNull();
      expect.soft(boundary.savePosition).toHaveBeenCalledTimes(2);
      expect.soft(boundary.recordCheck).not.toHaveBeenCalled();
      expect(boundary.decide).not.toHaveBeenCalled();
      expect(boundary.checkDecision).not.toHaveBeenCalled();
      expect(boundary.admit).not.toHaveBeenCalled();
      expect(boundary.continueAdmission).not.toHaveBeenCalled();
      expect(boundary.returnToEditor).not.toHaveBeenCalled();
    },
  );

  it.each([editor, history].flatMap(entry => ['load', 'error'].map(event => ({ entry, event }))))(
    'ignores a delayed image $event for the former evidence on the same ordinal from $entry',
    async ({ entry, event }) => {
      const value = readyAttempt();
      const set = value.pages!;
      const old = { page: set.pages[1].key, evidence: set.key };
      const replacementSet = { ...set, key: { ...set.key, pageSetDigest: hash('a') } };
      const selected = { ...old, evidence: replacementSet.key };
      const replacement = { ...value, pages: replacementSet, position: selected, checks: checked(replacementSet) };
      const boundary = service(confirmed(value));
      let candidate: HTMLImageElement | undefined;
      let delayNavigation = false;
      imageOutcomes.set(alternateImage, element => { candidate = element; });
      vi.mocked(boundary.readPage).mockImplementation(async (_, position) => ({
        ...set.pages[position.page.ordinal - 1], evidence: position.evidence,
        imageData: delayNavigation && position.page.ordinal === 2 && position.evidence.pageSetDigest === set.key.pageSetDigest
          ? alternateImage : image,
        text: position.evidence.pageSetDigest === set.key.pageSetDigest ? 'Earlier evidence text.' : 'Current evidence text.',
      }));
      const app = mount(entry, boundary);
      await flush();
      delayNavigation = true;
      press(app, 'next', ' ');
      await flush();
      expect(candidate).toBeDefined();
      expect(boundary.readPage).toHaveBeenLastCalledWith(binding, old);
      expect.soft(app.status()).not.toContain('Page 2 of 2. Page image shown.');
      expect.soft(boundary.savePosition).not.toHaveBeenCalled();
      vi.mocked(boundary.check).mockResolvedValueOnce(confirmed(replacement));
      press(app, 'check', ' ');
      await flush();
      expect(boundary.check).toHaveBeenLastCalledWith({ kind: 'original_operation', request: value.request });
      expect(vi.mocked(boundary.readPage).mock.calls.slice(-2)).toEqual([
        [binding, selected], [binding, { page: replacementSet.pages[0].key, evidence: replacementSet.key }],
      ]);
      const currentImage = app.root.querySelector('img');
      expect(currentImage?.alt).toBe('Saved CV page 2 of 2');
      expect(app.root.querySelector('pre')?.textContent).toBe('Current evidence text.');
      const status = app.status();
      if (event === 'load') completeImageLoad(candidate!);
      else candidate!.dispatchEvent(new Event('error'));
      await flush();
      expect(app.status()).toBe(status);
      expect(app.root.querySelector('img')).toBe(currentImage);
      expect(app.control('reviewed')).not.toBeNull();
      expect.soft(boundary.savePosition).not.toHaveBeenCalled();
      expect(boundary.recordCheck).not.toHaveBeenCalled();
      expect(boundary.decide).not.toHaveBeenCalled();
      expect(boundary.checkDecision).not.toHaveBeenCalled();
      expect(boundary.admit).not.toHaveBeenCalled();
      expect(boundary.continueAdmission).not.toHaveBeenCalled();
      expect(boundary.returnToEditor).not.toHaveBeenCalled();
    },
  );

  it.each([editor, history])('keeps later Return to editor through a cold page read in %s', async entry => {
    const current = readyAttempt();
    const boundary = service(confirmed(current));
    const page = deferred<DisplayPage | null>();
    vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
    const view = mount(entry, boundary);
    await flush();
    view.control('editor')!.focus();
    expect(document.activeElement).toBe(view.control('editor'));
    const item = current.pages!.pages[0];
    page.resolve({ ...item, evidence: current.pages!.key, imageData: image, text: 'First page' });
    await flush();
    expect(view.status()).toContain('Page 1 of 2');
    expect(document.activeElement).toBe(view.control('editor'));
    expectPassive(boundary);
  });

  it.each([editor, history].flatMap(entry => (['fit', 'editor'] as const).map(control => [entry, control] as const)))(
    'keeps the later %s entry control %s through delayed Next page and position refusal',
    async (entry, id) => {
      const current = readyAttempt();
      const boundary = service(confirmed(current));
      const view = mount(entry, boundary);
      await flush();
      const page = deferred<DisplayPage | null>();
      const position = deferred<Awaited<ReturnType<InspectionService['savePosition']>>>();
      vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
      vi.mocked(boundary.savePosition).mockReturnValueOnce(position.promise);
      press(view, 'next');
      view.control(id)!.focus();
      expect(document.activeElement).toBe(view.control(id));
      const item = current.pages!.pages[1];
      page.resolve({ ...item, evidence: current.pages!.key, imageData: image, text: lastPassage });
      await flush();
      expect(view.status()).toContain('Page 2 of 2');
      expect(view.control(id)?.disabled).toBe(false);
      expect.soft(document.activeElement).toBe(view.control(id));
      position.resolve({ outcome: 'refused', reason: 'evidence_unconfirmed' });
      await flush();
      expect(view.status()).toContain('page position could not be confirmed');
      expect(document.activeElement).toBe(view.control(id));
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, { page: item.key, evidence: current.pages!.key }, positionOrder('page-inspection', 1));
      expect(boundary.recordCheck).not.toHaveBeenCalled();
      expect(boundary.decide).not.toHaveBeenCalled();
      expect(boundary.admit).not.toHaveBeenCalled();
      expect(boundary.returnToEditor).not.toHaveBeenCalled();
    },
  );

  const pageFocusRecovery = [editor, history].flatMap(entry => (['next', 'previous'] as const)
    .flatMap(direction => ['credit-readability', direction === 'next' ? 'credit-continuity_to_next' : 'credit-continuity_from_previous']
      .map(control => ({ entry, direction, control }))));

  it.each(pageFocusRecovery)(
    'recovers from later $control focus when delayed $direction changes the exact page in $entry',
    async ({ entry, direction, control }) => {
      const current = readyAttempt();
      const set = current.pages!;
      const destination = direction === 'next' ? set.pages[1] : set.pages[0];
      if (direction === 'previous') current.position = { page: set.pages[1].key, evidence: set.key };
      const boundary = service(confirmed(current));
      const view = mount(entry, boundary);
      await flush();
      const page = deferred<DisplayPage | null>();
      vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
      press(view, direction);
      const previousFocus = view.control(control)!;
      expect(previousFocus?.textContent).toContain(`on page ${direction === 'next' ? 1 : 2}`);
      previousFocus.focus();
      expect(document.activeElement).toBe(previousFocus);
      page.resolve({ ...destination, evidence: set.key, imageData: image, text: lastPassage });
      await flush();
      expect(view.status()).toContain(`Page ${destination.key.ordinal} of 2`);
      expect(previousFocus.isConnected).toBe(false);
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, { page: destination.key, evidence: set.key }, positionOrder('page-inspection', 1));
      expect(boundary.recordCheck).toHaveBeenCalledTimes(0);
      expect(boundary.decide).toHaveBeenCalledTimes(0);
      expect(boundary.admit).toHaveBeenCalledTimes(0);
      expect(boundary.continueAdmission).toHaveBeenCalledTimes(0);
      const successor = direction === 'next' ? 'previous' : 'next';
      expect(view.control(successor)?.disabled).toBe(false);
      expect(document.activeElement).toBe(view.control(successor));
    },
  );

  it.each([editor, history])('recovers to Previous when text-only page disables later Fit focus in %s', async entry => {
    const current = readyAttempt();
    const boundary = service(confirmed(current));
    const view = mount(entry, boundary);
    await flush();
    const page = deferred<DisplayPage | null>();
    vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
    press(view, 'next');
    view.control('fit')!.focus();
    expect(document.activeElement).toBe(view.control('fit'));
    const item = current.pages!.pages[1];
    page.resolve({ ...item, evidence: current.pages!.key, imageData: null, text: lastPassage });
    await flush();
    expect(view.status()).toContain('Page 2 of 2');
    expect(view.status()).toContain('Ordered text is shown.');
    expect(view.control('fit')?.disabled).toBe(true);
    expect(view.control('previous')?.disabled).toBe(false);
    expectPassive(boundary);
    expect(document.activeElement).toBe(view.control('previous'));
  });

  it.each([editor, history])('announces the restored page 1 image while page 2 still holds layout review in %s', async entry => {
    const current = readyAttempt();
    const set = current.pages!;
    current.checks = checked(set);
    const boundary = service(confirmed(current));
    const view = mount(entry, boundary);
    await flush();
    expect(view.control('reviewed')).not.toBeNull();
    const textOnly = deferred<DisplayPage | null>();
    vi.mocked(boundary.readPage).mockReturnValueOnce(textOnly.promise);
    press(view, 'next');
    view.control('fit')!.focus();
    textOnly.resolve({ ...set.pages[1], evidence: set.key, imageData: null, text: lastPassage });
    await flush();
    expect(view.status()).toContain('Page 2 of 2');
    expect(view.status()).toContain('Ordered text is shown.');
    expect(view.root.querySelector('img')).toBeNull();
    expect(view.control('fit')?.disabled).toBe(true);
    expect(document.activeElement).toBe(view.control('previous'));
    expectPassive(boundary);

    press(view, 'previous', ' ');
    await flush();
    expect(view.root.querySelector('img')?.alt).toBe('Saved CV page 1 of 2');
    expect(view.root.querySelector('img')?.src).toBe(image);
    expect(view.control('fit')?.disabled).toBe(false);
    expect(document.activeElement).toBe(view.control('next'));
    expect(view.control('reviewed')).toBeNull();
    expect(view.root.textContent).toContain('Layout review incomplete');
    expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, { page: set.pages[0].key, evidence: set.key }, positionOrder('page-inspection', 1));
    expect(boundary.recordCheck).not.toHaveBeenCalled();
    expect(boundary.decide).not.toHaveBeenCalled();
    expect(boundary.admit).not.toHaveBeenCalled();
    expect(boundary.continueAdmission).not.toHaveBeenCalled();
    expect(view.status()).toContain('Page 1 of 2. Page image shown.');
    expect(view.status()).toContain('Page 2 image is unavailable.');
    expect(view.root.textContent).toContain('Page 2 image is unavailable.');
  });

  const concernNavigation = [editor, history].flatMap(entry => (['next', 'previous'] as const)
    .flatMap(direction => (['before navigation', 'during the delayed page read'] as const)
      .map(order => ({ entry, direction, order }))));

  it.each(concernNavigation)(
    'keeps the original concern and recovery entered $order across delayed $direction in $entry',
    async ({ entry, direction, order }) => {
      const current = readyAttempt();
      const set = current.pages!;
      const origin = set.pages[direction === 'next' ? 0 : 1];
      const destination = set.pages[direction === 'next' ? 1 : 0];
      current.position = { page: origin.key, evidence: set.key };
      const boundary = service(confirmed(current));
      vi.mocked(boundary.decide).mockImplementation(async submitted => {
        if (submitted.disposition.kind !== 'incomplete') throw new Error('incomplete decision expected');
        return { outcome: 'committed', decision: {
          request: submitted, pageCount: 2, reviewer, checks: [], findings: [submitted.disposition.finding],
        } };
      });
      const view = mount(entry, boundary, 'retained-concern', 'retained-incomplete-decision');
      await flush();
      press(view, 'incomplete');
      const reason = `The footer on page ${origin.key.ordinal} clips the last line.`;
      const recovery = 'Open the editor to correct the footer.';
      const field = (kind: 'reason' | 'recovery') =>
        view.root.querySelector<HTMLTextAreaElement>(`[data-inspection-control="concern-${kind}"]`);
      const edit = () => {
        for (const [kind, text] of [['reason', reason], ['recovery', recovery]] as const) {
          const input = field(kind)!;
          input.focus();
          input.value = text;
          input.dispatchEvent(new Event('input'));
        }
      };
      const page = deferred<DisplayPage | null>();
      vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
      if (order === 'before navigation') edit();
      press(view, direction);
      if (order === 'during the delayed page read') edit();
      const staleForm = field('reason')!.form!;
      expect(boundary.readPage).toHaveBeenLastCalledWith(binding, { page: destination.key, evidence: set.key });
      expect(boundary.savePosition).not.toHaveBeenCalled();
      expect(boundary.decide).not.toHaveBeenCalled();
      page.resolve({ ...destination, evidence: set.key, imageData: image, text: lastPassage });
      await flush();
      const back = direction === 'next' ? 'previous' : 'next';
      expect(view.status()).toContain(`Page ${destination.key.ordinal} of 2`);
      expect(document.activeElement).toBe(view.control(back));
      expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, { page: destination.key, evidence: set.key }, positionOrder('page-inspection', 1));
      if (view.control('save-incomplete')) press(view, 'save-incomplete');
      await flush();
      expect(boundary.decide).not.toHaveBeenCalled();
      expect(staleForm.isConnected).toBe(false);
      staleForm.dispatchEvent(new Event('submit', { cancelable: true }));
      expect(boundary.decide).not.toHaveBeenCalled();
      expect(view.status()).toContain(`Concern draft kept for page ${origin.key.ordinal}.`);
      expect(field('reason')).toBeNull();
      expect(field('recovery')).toBeNull();

      press(view, back);
      await flush();
      expect(field('reason')?.value).toBe(reason);
      expect(field('recovery')?.value).toBe(recovery);
      expect(boundary.savePosition).toHaveBeenCalledTimes(2);
      expect(boundary.savePosition).toHaveBeenLastCalledWith(binding, { page: origin.key, evidence: set.key }, positionOrder('page-inspection', 2));
      expect(boundary.decide).not.toHaveBeenCalled();
      press(view, 'save-incomplete', ' ');
      await flush();
      expect(boundary.decide).toHaveBeenCalledExactlyOnceWith({
        operationId: 'retained-incomplete-decision', binding, evidence: set.key, settlementRevision: current.settlementRevision,
        disposition: { kind: 'incomplete', finding: {
          id: 'retained-concern', checkName: 'Review concern', state: 'problem', reason, recovery,
          expectedPassages: [], location: { kind: 'page', page: origin.key },
        } },
      });
      expect(view.status()).toContain('Incomplete review recorded.');
      expect(boundary.recordCheck).not.toHaveBeenCalled();
      expect(boundary.admit).not.toHaveBeenCalled();
      expect(boundary.continueAdmission).not.toHaveBeenCalled();
    },
  );

  const concernReadback = [editor, history].flatMap(entry => [true, false].map(pageFirst => ({ entry, pageFirst,
    firstReply: pageFirst ? 'the navigation reply' : 'the inspection Check' })));

  it.each(concernReadback)(
    'withdraws a concern when exact page evidence changes and $firstReply settles first in $entry',
    async ({ entry, pageFirst }) => {
      const current = readyAttempt();
      const set = current.pages!;
      const changedPage = { ...set.pages[0], key: { ...set.pages[0].key, imageDigest: hash('a'), textDigest: hash('b') } };
      const changedSet = { ...set, key: { ...set.key, pageSetDigest: hash('c') }, pages: [changedPage, set.pages[1]] };
      const replacement = { ...current, pages: changedSet, settlementRevision: current.settlementRevision + 1 };
      const boundary = service(confirmed(current));
      const view = mount(entry, boundary);
      await flush();
      press(view, 'incomplete');
      const reason = view.root.querySelector<HTMLTextAreaElement>('[data-inspection-control="concern-reason"]')!;
      const recovery = view.root.querySelector<HTMLTextAreaElement>('[data-inspection-control="concern-recovery"]')!;
      for (const [field, text] of [[reason, 'The first line overlaps.'], [recovery, 'Correct the heading.']] as const) {
        field.value = text;
        field.dispatchEvent(new Event('input'));
      }
      const staleForm = reason.form!;
      const navigation = deferred<DisplayPage | null>();
      const check = deferred<AdmissionReadback>();
      vi.mocked(boundary.readPage).mockReturnValueOnce(navigation.promise).mockResolvedValueOnce({
        ...changedPage, evidence: changedSet.key, imageData: image, text: 'Replacement heading',
      });
      vi.mocked(boundary.check).mockReturnValueOnce(check.promise);
      // Replacement evidence is already current natively while the old page and Check replies are held.
      vi.mocked(boundary.reservePosition).mockResolvedValueOnce({ outcome: 'refused', reason: 'evidence_unconfirmed' });
      press(view, 'next');
      press(view, 'check', ' ');
      const laterPage = { ...set.pages[1], evidence: set.key, imageData: image, text: lastPassage };
      if (pageFirst) navigation.resolve(laterPage);
      else check.resolve(confirmed(replacement));
      await flush();
      staleForm.dispatchEvent(new Event('submit', { cancelable: true }));
      expectPassive(boundary);
      if (pageFirst) check.resolve(confirmed(replacement));
      else navigation.resolve(laterPage);
      await flush();

      expect(vi.mocked(boundary.readPage).mock.calls.slice(-2)).toEqual(changedSet.pages.map(({ key: page }) =>
        [binding, { page, evidence: changedSet.key }]));
      expect(view.status()).toContain('Page 1 of 2. Page image shown.');
      expect(view.status()).toContain('The concern draft for page 1 was withdrawn because the evidence changed.');
      expect(view.root.textContent).toContain('Replacement heading');
      expect(view.control('save-incomplete')).toBeNull();
      press(view, 'incomplete');
      expect(view.root.querySelector<HTMLTextAreaElement>('[data-inspection-control="concern-reason"]')?.value).toBe('');
      expect(view.root.querySelector<HTMLTextAreaElement>('[data-inspection-control="concern-recovery"]')?.value).toBe('');
      expect(boundary.reservePosition).toHaveBeenCalledTimes(pageFirst ? 1 : 0);
      expectPassive(boundary);
    },
  );

  it.each([editor, history])('recovers to Check when unresolved read removes later Return to editor focus in %s', async entry => {
    const current = readyAttempt();
    const boundary = service(confirmed(current));
    const view = mount(entry, boundary);
    await flush();
    const check = deferred<AdmissionReadback>();
    vi.mocked(boundary.check).mockReturnValueOnce(check.promise);
    press(view, 'check');
    view.control('editor')!.focus();
    expect(document.activeElement).toBe(view.control('editor'));
    check.resolve({ outcome: 'unconfirmed', reason: 'inspection_state_unreadable' });
    await flush();
    expect(view.control('editor')).toBeNull();
    expect(view.status()).toContain('Check this saved version');
    expectPassive(boundary);
    expect(document.activeElement).toBe(view.control('check'));
  });

  it.each([editor, history])('uses Check when the local page successor cannot take focus in %s', async entry => {
    const current = readyAttempt();
    const boundary = service(confirmed(current));
    const view = mount(entry, boundary);
    await flush();
    const page = deferred<DisplayPage | null>();
    vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
    press(view, 'next');
    view.control('fit')!.focus();
    const focus = HTMLElement.prototype.focus;
    const rejectedFocus = vi.fn();
    vi.spyOn(HTMLElement.prototype, 'focus').mockImplementation(function (this: HTMLElement) {
      if (this.dataset.inspectionControl === 'previous') rejectedFocus();
      else focus.call(this);
    });
    const item = current.pages!.pages[1];
    page.resolve({ ...item, evidence: current.pages!.key, imageData: null, text: lastPassage });
    await flush();
    expect(rejectedFocus).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(view.control('check'));
    expect(view.status()).toContain('Page 2 of 2');
    expectPassive(boundary);
  });

  it.each([editor, history])('leaves later navigation focus alone while inactive during Previous in %s', async entry => {
    const current = readyAttempt();
    current.position = { page: current.pages!.pages[1].key, evidence: current.pages!.key };
    const boundary = service(confirmed(current));
    const view = mount(entry, boundary);
    await flush();
    const page = deferred<DisplayPage | null>();
    vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
    press(view, 'previous');
    const back = view.control('back')!;
    back.focus();
    expect(document.activeElement).toBe(back);
    vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    window.dispatchEvent(new Event('blur'));
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    const item = current.pages!.pages[0];
    page.resolve({ ...item, evidence: current.pages!.key, imageData: image, text: 'First page' });
    await flush();
    expect(view.status()).toContain('Page 1 of 2');
    expect(document.activeElement).toBe(back);
    expect(focus).toHaveBeenCalledTimes(0);
    expect(boundary.savePosition).toHaveBeenCalledExactlyOnceWith(binding, { page: item.key, evidence: current.pages!.key }, positionOrder('page-inspection', 1));
    expect(boundary.admit).toHaveBeenCalledTimes(0);
    expect(boundary.continueAdmission).toHaveBeenCalledTimes(0);
    expect(boundary.recordCheck).toHaveBeenCalledTimes(0);
    expect(boundary.decide).toHaveBeenCalledTimes(0);
    expect(boundary.returnToEditor).toHaveBeenCalledTimes(0);
  });

  it.each([editor, history])('preserves Readability focus only for the same page evidence after Check in %s', async entry => {
    const current = readyAttempt();
    const boundary = service(confirmed(current));
    const view = mount(entry, boundary);
    await flush();
    const replacement = structuredClone(current);
    replacement.pages!.key.pageSetDigest = hash('c');
    replacement.pages!.pages[0].key.imageDigest = hash('d');
    for (const [result, successor] of [[current, 'credit-readability'], [replacement, 'check']] as const) {
      const check = deferred<AdmissionReadback>();
      vi.mocked(boundary.check).mockReturnValueOnce(check.promise);
      press(view, 'check');
      const earlier = view.control('credit-readability')!;
      earlier.focus();
      expect(document.activeElement).toBe(earlier);
      const item = result.pages!.pages[0];
      vi.mocked(boundary.readPage).mockResolvedValueOnce({
        ...item, evidence: result.pages!.key, imageData: image, text: 'Verified first page',
      });
      check.resolve(confirmed(result));
      await flush();
      expect(view.status()).toContain('Page 1 of 2');
      expect(view.control('credit-readability')?.disabled).toBe(false);
      expect(document.activeElement).toBe(view.control(successor));
      expectPassive(boundary);
    }
  });

  it.each([editor, history])('keeps the page-read successor through delayed position refusal in %s', async entry => {
    const boundary = service(confirmed(readyAttempt()));
    const view = mount(entry, boundary);
    await flush();
    const position = deferred<Awaited<ReturnType<InspectionService['savePosition']>>>();
    vi.mocked(boundary.savePosition).mockReturnValueOnce(position.promise);
    press(view, 'next', ' ');
    await flush();
    expect(document.activeElement).toBe(view.control('previous'));
    position.resolve({ outcome: 'refused', reason: 'evidence_unconfirmed' });
    await flush();
    expect(view.status()).toContain('page position could not be confirmed');
    expect(document.activeElement).toBe(view.control('previous'));
    expect(boundary.savePosition).toHaveBeenCalledOnce();
    expect(boundary.recordCheck).not.toHaveBeenCalled();
    expect(boundary.decide).not.toHaveBeenCalled();
    expect(boundary.admit).not.toHaveBeenCalled();
  });

  it.each([editor, history])('leaves later external focus alone through page read and position refusal in %s', async entry => {
    const current = readyAttempt();
    const boundary = service(confirmed(current));
    const view = mount(entry, boundary);
    await flush();
    const page = deferred<DisplayPage | null>();
    const position = deferred<Awaited<ReturnType<InspectionService['savePosition']>>>();
    vi.mocked(boundary.readPage).mockReturnValueOnce(page.promise);
    vi.mocked(boundary.savePosition).mockReturnValueOnce(position.promise);
    press(view, 'next');
    view.origin.focus();
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    const item = current.pages!.pages[1];
    page.resolve({ ...item, evidence: current.pages!.key, imageData: image, text: lastPassage });
    await flush();
    expect(view.status()).toContain('Page 2 of 2');
    expect(document.activeElement).toBe(view.origin);
    position.resolve({ outcome: 'refused', reason: 'evidence_unconfirmed' });
    await flush();
    expect(view.status()).toContain('page position could not be confirmed');
    expect(document.activeElement).toBe(view.origin);
    expect(focus).not.toHaveBeenCalled();
    expect(boundary.savePosition).toHaveBeenCalledOnce();
    expect(boundary.recordCheck).not.toHaveBeenCalled();
    expect(boundary.decide).not.toHaveBeenCalled();
    expect(boundary.continueAdmission).not.toHaveBeenCalled();
  });

  it.each([editor, history])('returns to the visible containing heading when the initiating control has a hidden ancestor in %s', async entry => {
    const boundary = service();
    const view = mount(entry, boundary);
    await flush();
    const hidden = document.createElement('div');
    hidden.hidden = true;
    view.origin.before(hidden);
    hidden.append(view.origin);
    press(view, 'back');
    expect(view.back).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe(view.title);
    expectPassive(boundary);
  });

  it('uses native button focus, a polite live region, full expected passages and ordered selectable page text', async () => {
    const value = readyAttempt();
    const set = value.pages!;
    const clip: Finding = { id: 'clip', checkName: 'Clipping', state: 'problem',
      reason: 'The final line is visibly clipped.', recovery: 'Return to the editor for a corrected version.',
      location: { kind: 'page', page: set.pages[1].key }, expectedPassages: [lastPassage] };
    const unknown: Finding = { id: 'uncertain', checkName: 'Ambiguous wrap', state: 'unverified',
      reason: 'Two locations remain possible.', recovery: 'Check the retained review.',
      location: { kind: 'unverified' }, expectedPassages: ['Full first candidate.', 'Full second candidate.'] };
    value.findings = [clip, unknown];
    const supplied = service(confirmed(value));
    const app = mount(editor, supplied);
    expect(document.activeElement).toBe(app.root.querySelector('h1'));
    expect(app.status()).toContain('Reading saved inspection');
    expect(app.root.querySelector('[role="status"]')?.getAttribute('aria-live')).toBe('polite');
    await flush();
    expect(document.activeElement).toBe(app.root.querySelector('h1'));
    expect(app.root.textContent).toContain('Page 1 of 2');
    expect(app.control('previous')?.disabled).toBe(true);
    expect(app.control('next')?.disabled).toBe(false);
    expect(app.root.textContent).toContain('Extracted text matches this saved version');
    expect(app.root.textContent).toContain('Pages ready for review');
    expect(app.root.textContent).toContain('Layout review incomplete');
    expect(app.control('reviewed')).toBeNull();
    const list = app.root.querySelector('ul[aria-labelledby]')!;
    expect(document.getElementById(list.getAttribute('aria-labelledby')!)?.textContent).toBe('Findings and checks');
    expect(list.textContent).toContain('Clipping · Problem');
    expect(list.textContent).toContain('Blank page · Unverified');
    expect(list.textContent).toContain('Frame and margins · Unverified');
    expect(list.textContent).toContain('Location unverified');
    press(app, 'finding-uncertain');
    expect(app.status()).toContain('Location unverified');
    expect(app.root.textContent).toContain('Full first candidate.');
    expect(app.root.textContent).toContain('Full second candidate.');
    expect(supplied.savePosition).not.toHaveBeenCalled();
    press(app, 'finding-clip', ' ');
    await flush();
    expect(app.status()).toContain('Page 2 of 2');
    expect(app.root.querySelector('img')?.alt).toBe('Saved CV page 2 of 2');
    expect([...app.root.querySelectorAll('pre')].map(node => node.textContent)).toEqual([lastPassage, lastPassage]);
    expect(supplied.savePosition).toHaveBeenCalledExactlyOnceWith(binding, { page: set.pages[1].key, evidence: set.key }, positionOrder('page-inspection', 1));
    expect(supplied.recordCheck).not.toHaveBeenCalled();
    expect(supplied.decide).not.toHaveBeenCalled();
    expect(app.control('next')?.disabled).toBe(true);
    expect(app.control('reviewed')).toBeNull();
    press(app, 'zoom-in');
    expect(app.root.querySelector('img')?.style.width).toBe('125%');
    press(app, 'pan-right');
    expect(app.root.querySelector('[aria-label="Page image"]')?.scrollLeft).toBe(100);
    press(app, 'fit');
    expect(app.root.querySelector('img')?.style.width).toBe('100%');

    press(app, 'editor');
    await flush();
    expect(supplied.returnToEditor).toHaveBeenCalledExactlyOnceWith(binding.opportunity);
    expect(app.status()).toContain('original opportunity is unavailable');
    expect(app.root.textContent).toContain(clip.reason);
    press(app, 'back');
    expect(document.activeElement).toBe(app.origin);
    expect(app.back).toHaveBeenCalledOnce();
  });

  it.each(['missing', 'mismatched', 'verified'])('cold-resumes an unchecked page with %s position evidence without credit or writes', async fault => {
    const value = readyAttempt();
    const set = value.pages!;
    value.position = { evidence: set.key, page: set.pages[1].key };
    if (fault === 'mismatched') value.position.page = { ...value.position.page, imageDigest: hash('a') };
    const supplied = service(confirmed(value));
    if (fault === 'missing') vi.mocked(supplied.readPage).mockResolvedValueOnce(null);
    const app = mount(history, supplied);
    await flush();
    expect(document.activeElement).toBe(app.root.querySelector('h1'));
    expect(app.root.textContent).toContain(`Page ${fault === 'verified' ? 2 : 1} of 2`);
    if (fault !== 'verified') expect(app.status()).toContain('Saved page evidence is unavailable or mismatched');
    expect(app.control('check')).not.toBeNull();
    expect(app.control('reviewed')).toBeNull();
    expect(supplied.savePosition).not.toHaveBeenCalled();
    expect(supplied.recordCheck).not.toHaveBeenCalled();
    expect(supplied.admit).not.toHaveBeenCalled();
    app.origin.remove();
    press(app, 'back');
    expect(document.activeElement).toBe(app.title);
  });

  it.each(['page', 'continuity', 'finding', 'coverage', 'image'] as const)('holds completion with an unresolved %s', async blocker => {
    const value = readyAttempt();
    const set = value.pages!;
    value.checks = checked(set);
    if (blocker === 'page') value.checks = value.checks.filter(check => check.page.ordinal === 1);
    if (blocker === 'continuity') value.checks = value.checks.filter(check => check.kind !== 'continuity_from_previous');
    if (blocker === 'coverage') set.coverageComplete = false;
    if (blocker === 'finding') value.findings = [{
      id: 'ambiguous', checkName: 'Unresolved line', state: 'unverified', reason: 'Location unverified.',
      recovery: 'Check again.', location: { kind: 'unverified' }, expectedPassages: [lastPassage],
    }];
    const supplied = service(confirmed(value));
    if (blocker === 'image') {
      const standIn = supplied.readPage;
      supplied.readPage = vi.fn<InspectionService['readPage']>(async (saved, position) => {
        const page = await standIn(saved, position);
        return page && { ...page, imageData: null };
      });
    }
    const app = mount(history, supplied);
    await flush();
    expect(app.control('reviewed')).toBeNull();
    expect(app.root.textContent).toContain('Layout review incomplete');
    if (blocker === 'image') {
      expect(app.root.textContent).toContain('Extracted text matches this saved version');
      expect(app.root.textContent).not.toContain('Pages ready for review');
      expect(app.root.querySelector('pre')?.textContent).toContain('Café archive assistant');
    }
  });

  it('credits a deliberate check separately from navigation and records an incomplete decision with recovery', async () => {
    const value = readyAttempt();
    const pages = value.pages!;
    const supplied = service(confirmed(value));
    const credit: PageCheck = { page: pages.pages[0].key, kind: 'blank_page', state: 'completed' };
    vi.mocked(supplied.recordCheck).mockResolvedValueOnce(confirmed({ ...value, checks: [credit], settlementRevision: 1 }));
    vi.mocked(supplied.decide).mockImplementation(async submitted => {
      expect(submitted.disposition.kind).toBe('incomplete');
      if (submitted.disposition.kind !== 'incomplete') throw new Error('incomplete decision expected');
      return { outcome: 'committed', decision: {
        request: submitted, pageCount: 2, reviewer, checks: [credit], findings: [submitted.disposition.finding],
      } };
    });
    const app = mount(editor, supplied, 'concern-identity', 'incomplete-decision');
    await flush();
    press(app, 'credit-blank_page');
    await flush();
    expect(supplied.recordCheck).toHaveBeenCalledExactlyOnceWith(binding, pages.key, credit);
    expect(supplied.savePosition).not.toHaveBeenCalled();
    expect(app.root.textContent).toContain('Blank page · Completed');
    press(app, 'incomplete');
    for (const [control, text] of [
      ['concern-reason', 'The line crosses the frame.'], ['concern-recovery', 'Open the editor for correction.'],
    ]) {
      const field = app.root.querySelector<HTMLTextAreaElement>(`textarea[data-inspection-control="${control}"]`)!;
      field.value = text;
      field.dispatchEvent(new Event('input'));
    }
    press(app, 'save-incomplete');
    await flush();
    expect(supplied.decide).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
      operationId: 'incomplete-decision', disposition: { kind: 'incomplete', finding: {
        id: 'concern-identity', checkName: 'Review concern', state: 'problem', reason: 'The line crosses the frame.',
        recovery: 'Open the editor for correction.', expectedPassages: [], location: { kind: 'page', page: pages.pages[0].key },
      } }, settlementRevision: 1,
    }));
    expect(app.root.textContent).toContain('Open the editor for correction.');
    expect(app.root.textContent).toContain('Layout review incomplete');
  });

  it('checks a pending decision independently, ignores its late reply and recovers the exact summary on cold return', async () => {
    const value = readyAttempt();
    const set = value.pages!;
    value.checks = checked(set);
    value.settlementRevision = 21;
    const supplied = service(confirmed(value));
    const late = deferred<DecisionReadback>();
    vi.mocked(supplied.decide).mockReturnValueOnce(late.promise);
    const app = mount(editor, supplied, 'explicit-review');
    await flush();
    expect(supplied.decide).not.toHaveBeenCalled();
    press(app, 'reviewed');
    const submitted: DecisionRequest = {
      operationId: 'explicit-review', binding, evidence: set.key, settlementRevision: 21, disposition: { kind: 'reviewed' },
    };
    expect(supplied.decide).toHaveBeenCalledExactlyOnceWith(submitted);
    expect(app.control('reviewed')).toBeNull();
    expect(document.activeElement).toBe(app.control('check-decision'));
    vi.mocked(supplied.checkDecision).mockResolvedValueOnce({ outcome: 'pending', request: submitted });
    press(app, 'check-decision', ' ');
    await flush();
    expect(app.status()).toContain('unconfirmed');
    const decision: Decision = { request: submitted, pageCount: 2, reviewer, checks: value.checks, findings: [] };
    vi.mocked(supplied.checkDecision).mockResolvedValueOnce({ outcome: 'committed', decision });
    press(app, 'check-decision');
    await flush();
    expect(supplied.checkDecision).toHaveBeenLastCalledWith(submitted);
    const message = `Synthetic reviewer reviewed all 2 actual pages of version ${binding.fileVersionId}.`;
    expect(app.status()).toContain(message);
    const coldService = service(confirmed({ ...value, decision }));
    const cold = mount(history, coldService);
    await flush();
    expect(cold.root.textContent).toContain(message);
    expect(cold.root.textContent).toContain(reviewer.time);
    expect(document.activeElement).toBe(cold.root.querySelector('h1'));
    late.resolve({ outcome: 'refused', request: submitted, reason: 'revision_changed' });
    await flush();
    expect(app.root.textContent).toContain(message);
    expect(cold.root.textContent).toContain(message);
    expect(document.activeElement).toBe(cold.root.querySelector('h1'));
    expect(coldService.decide).not.toHaveBeenCalled();
    expect(coldService.savePosition).not.toHaveBeenCalled();
  });

  it.each(directions)('requires exact passive Check of a durably refused decision lost from %s before deciding in %s', async (origin, reopened) => {
    const value = readyAttempt();
    const set = value.pages!;
    value.checks = checked(set);
    value.settlementRevision = 21;
    const submitted: DecisionRequest = { operationId: 'lost-reviewed-decision', binding, evidence: set.key,
      settlementRevision: 21, disposition: { kind: 'reviewed' } };
    const refusal = { outcome: 'refused', request: submitted, reason: 'evidence_unconfirmed' } as const;
    const following = { ...value, decisionRecovery: refusal };
    const originService = service(confirmed(value));
    vi.mocked(originService.decide).mockRejectedValueOnce(new Error('Durable refusal acknowledgement lost'));
    const open = mount(origin, originService, submitted.operationId);
    await flush();
    press(open, 'reviewed');
    await flush();
    expect(originService.decide).toHaveBeenCalledExactlyOnceWith(submitted);
    expect(open.control('check-decision')).not.toBeNull();
    press(open, 'back');

    const coldService = service(confirmed(following));
    const cold = mount(reopened, coldService, 'different-decision');
    await flush();
    expect(cold.control('reviewed'), 'cold view must hold completion after the lost durable refusal').toBeNull();
    expect(cold.control('incomplete')).toBeNull();
    expect(cold.control('check-decision')).not.toBeNull();
    expect(document.activeElement).toBe(cold.root.querySelector('h1'));
    expect(cold.root.textContent).toContain('Blank page · Completed');
    expect(coldService.checkDecision).not.toHaveBeenCalled();
    expect(coldService.decide).not.toHaveBeenCalled();
    const differentPages = { ...submitted, evidence: { ...set.key, pageSetDigest: hash('a') } };
    const foreign = { ...submitted, binding: { ...binding, fileVersionId: 'foreign-version' } };
    for (const response of [
      { outcome: 'pending', request: submitted },
      { outcome: 'unconfirmed', reason: 'operation_unobserved' },
      { ...refusal, request: differentPages },
      { ...refusal, request: foreign },
      { ...refusal, reason: 'unexpected_reason' },
      { outcome: 'committed', decision: { request: submitted, reviewer, pageCount: 2, checks: [], findings: [] } },
    ] as DecisionReadback[]) {
      vi.mocked(coldService.checkDecision).mockResolvedValueOnce(response);
      press(cold, 'check-decision', ' ');
      await flush();
      expect(coldService.checkDecision).toHaveBeenLastCalledWith(submitted);
      expect(cold.control('incomplete')).toBeNull();
      expect(cold.status()).toContain('unconfirmed');
      expect(cold.root.textContent).toContain('Blank page · Completed');
    }
    vi.mocked(coldService.checkDecision).mockResolvedValueOnce(refusal);
    press(cold, 'check-decision');
    await flush();
    expect(coldService.checkDecision).toHaveBeenLastCalledWith(submitted);
    expect(cold.status()).toContain('exact evidence could not be verified');
    vi.mocked(coldService.check).mockResolvedValue(confirmed(following));
    press(cold, 'check');
    await flush();
    expect(cold.control('incomplete')).not.toBeNull();
    expect(cold.root.textContent).toContain('Blank page · Completed');
    expect(coldService.decide).not.toHaveBeenCalled();
    expect(coldService.admit).not.toHaveBeenCalled();
    expect(coldService.savePosition).not.toHaveBeenCalled();
    expect(coldService.recordCheck).not.toHaveBeenCalled();
    press(cold, 'incomplete');
    for (const [control, text] of [
      ['concern-reason', 'The footer overlaps the last line.'], ['concern-recovery', 'Return to the editor.'],
    ]) {
      const field = cold.root.querySelector<HTMLTextAreaElement>(`textarea[data-inspection-control="${control}"]`)!;
      field.value = text;
      field.dispatchEvent(new Event('input'));
    }
    press(cold, 'save-incomplete');
    await flush();
    expect(coldService.decide).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
      operationId: expect.any(String), binding, evidence: set.key, settlementRevision: value.settlementRevision,
      disposition: expect.objectContaining({ kind: 'incomplete' }),
    }));
    expect(vi.mocked(coldService.decide).mock.calls[0][0].operationId).not.toBe(submitted.operationId);
  });

  it.each([editor, history])('preserves the latest durable decision refusal when an older page read resolves in %s', async entry => {
    const value = readyAttempt();
    const set = value.pages!;
    const submitted: DecisionRequest = { operationId: 'original-refused-decision', binding, evidence: set.key,
      settlementRevision: value.settlementRevision, disposition: { kind: 'reviewed' } };
    value.checks = checked(set);
    const refusal = { outcome: 'refused', request: submitted, reason: 'revision_changed' } as const;
    const retained = { ...value, decisionRecovery: refusal };
    const supplied = service(confirmed(retained));
    const delayedPage = deferred<DisplayPage | null>();
    vi.mocked(supplied.readPage).mockReturnValueOnce(delayedPage.promise);
    vi.mocked(supplied.checkDecision).mockResolvedValueOnce(refusal);
    const cold = mount(entry, supplied);
    await flush();
    expect(vi.mocked(supplied.readPage).mock.calls).toEqual(set.pages.map(({ key: page }) =>
      [binding, { page, evidence: set.key }]));
    press(cold, 'check-decision', ' ');
    await flush();
    const reason = 'Page checks or findings changed before the decision settled.';
    const liveRefusal = cold.status();
    expect(liveRefusal).toContain(reason);
    expect(liveRefusal).toContain('Check the inspection before making another decision.');
    delayedPage.resolve(null);
    await flush();
    expect(supplied.checkDecision).toHaveBeenCalledExactlyOnceWith(submitted);
    expect(cold.control('reviewed')).toBeNull();
    expect(cold.control('incomplete')).toBeNull();
    expect(cold.root.textContent).toContain('Blank page · Historical (previously completed)');
    expect(cold.status()).toBe(liveRefusal);
    expect(cold.root.textContent).toContain(reason);
    expectPassive(supplied);
    press(cold, 'check');
    await flush();
    expect(cold.control('reviewed')).not.toBeNull();
    expectPassive(supplied);
  });

  it('keeps the original decision Check when the displayed page set changes and ignores its reply after Back', async () => {
    const value = readyAttempt();
    const set = value.pages!;
    value.checks = checked(set);
    const request: DecisionRequest = { operationId: 'original-page-decision', binding, evidence: set.key,
      settlementRevision: 0, disposition: { kind: 'reviewed' } };
    const supplied = service(confirmed({ ...value, pendingDecision: request }));
    const open = mount(editor, supplied);
    await flush();
    expect(open.control('check-decision')).not.toBeNull();
    expect(open.control('reviewed')).toBeNull();
    expect(supplied.checkDecision).not.toHaveBeenCalled();

    const newPages = { ...set, key: { ...set.key, pageSetDigest: hash('a') } };
    vi.mocked(supplied.check).mockResolvedValue(confirmed({ ...value, pages: newPages, checks: [] }));
    press(open, 'check');
    await flush();
    expect(open.root.textContent).toContain('Blank page · Unverified');
    expect(open.root.textContent).toContain(request.operationId);
    expect(open.control('incomplete')).toBeNull();
    expect(open.control('check-decision')).not.toBeNull();
    const refusal = { outcome: 'refused', request, reason: 'evidence_unconfirmed' } as const;
    for (const invalid of [
      { ...refusal, request: { ...request, evidence: newPages.key } },
      { ...refusal, reason: 'decision_pending' },
    ] as const) {
      vi.mocked(supplied.checkDecision).mockResolvedValueOnce(invalid);
      press(open, 'check-decision', ' ');
      await flush();
      expect(supplied.checkDecision).toHaveBeenLastCalledWith(request);
      expect(open.control('incomplete')).toBeNull();
      expect(open.status()).toContain('unconfirmed');
    }

    const late = deferred<DecisionReadback>();
    vi.mocked(supplied.checkDecision).mockReturnValueOnce(late.promise);
    press(open, 'check-decision');
    expect(supplied.checkDecision).toHaveBeenLastCalledWith(request);
    press(open, 'back');
    expect(document.activeElement).toBe(open.origin);
    const coldService = service(confirmed({ ...value, decisionRecovery: refusal }));
    const cold = mount(history, coldService);
    await flush();
    const coldStatus = cold.status();
    late.resolve(refusal);
    await flush();
    expect(open.root.querySelector('section')).toBeNull();
    expect(cold.control('reviewed')).toBeNull();
    expect(cold.control('check-decision')).not.toBeNull();
    expect(cold.status()).toBe(coldStatus);
    expect(document.activeElement).toBe(cold.root.querySelector('h1'));
    expect(coldService.checkDecision).not.toHaveBeenCalled();
    for (const boundary of [supplied, coldService]) {
      expect(boundary.decide).not.toHaveBeenCalled();
      expect(boundary.admit).not.toHaveBeenCalled();
      expect(boundary.savePosition).not.toHaveBeenCalled();
      expect(boundary.recordCheck).not.toHaveBeenCalled();
    }
  });

  it('holds decision actions when cold readback omits or substitutes the decision recovery binding', async () => {
    const value = readyAttempt();
    const set = value.pages!;
    value.checks = checked(set);
    const modified: DecisionRequest = { operationId: 'refused-decision', binding,
      evidence: { ...set.key, pageSetDigest: hash('a') }, settlementRevision: 0, disposition: { kind: 'reviewed' } };
    const { decisionRecovery: _omitted, ...partial } = value;
    for (const received of [partial as AttemptReadback, { ...value, decisionRecovery: {
      outcome: 'refused', request: modified, reason: 'evidence_unconfirmed',
    } } as const]) {
      const supplied = service(confirmed(received));
      const cold = mount(history, supplied);
      await flush();
      expect(cold.root.textContent).toContain(binding.fileVersionId);
      expect(cold.root.textContent).not.toContain(modified.operationId);
      expect(cold.control('reviewed')).toBeNull();
      expect(cold.control('incomplete')).toBeNull();
      expect(cold.control('check')).not.toBeNull();
      expect(supplied.checkDecision).not.toHaveBeenCalled();
      expect(supplied.decide).not.toHaveBeenCalled();
      expect(supplied.savePosition).not.toHaveBeenCalled();
    }
  });
});
