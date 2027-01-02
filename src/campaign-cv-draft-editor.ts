import { mountCvLayoutComparison } from './campaign-cv-layout-editor';
import type { GraphicalFileReference } from './campaign-cv-graphical-action';
import { markCvWordingOpener, watchCvDecisionKeys } from './campaign-cv-decision-key';
import { isSectionInsertion, restoredPosition, sameSection, sectionParagraphs, withoutSection, type LocalOmission } from './campaign-cv-section-membership';
import { changesMembership, fitOrderCheck, keepSectionReaderVisible, revealSectionSaveHint, sectionRecovery, passedDetailsChange, watchSaveRead, type PendingOrder } from './campaign-cv-section-recovery';
import { compareSections, type SectionComparison } from './campaign-cv-section-comparison';
import { provesReapplication, supersededOrder } from './campaign-cv-order-choice';
import type { MaterialOperation, MaterialReview } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import { distinctGeneratedVersion } from './campaign-material-document';
import type { SavedCvReceipts } from './saved-cv-receipt';
import { revealSavedCvControl, savedCvReceiptControl, watchCvFilePointer, watchCvFileReader } from './saved-cv-receipt-view';
import { mountCampaignCvWordingEditor, type OpenCareerProfile, type AppStatusPublication } from './campaign-cv-wording-editor';
import { focusWordingControl } from './unsaved-wording-departure';
import type { ParagraphTarget } from './campaign-cv-wording';
import { captureDocumentScroll, documentRecoveryFeedback, visibleMaterialFocus } from './document-recovery-feedback';
import { observeReviewText } from './review-text-interaction';
import type { StatusPublication } from './workspace-controls';
import { focusWorkspaceControl, revealWorkspaceControl } from './workspace-focus';
import { attachSectionDrag } from './campaign-cv-section-drag';
import { createCvOrderFeedback, type CvOrderOutcome, type PublishOrderResult } from './campaign-cv-order-feedback';
import { documentLines, isLaterVersion, laterVersionWords } from './document-lines';
import {
  exactOperation, sameValue, sameOrder, sameGroups, validDraftSaveHistory, validDraftView, validOrder, validOrderCheck, validOrderPage, validOrderSave,
  type DraftView, type CvDraftService, type CvDraftWorkspace, type ExportReceipt, type ExportReference, type FactReference, type OrderAdvisory, type OrderCheck,
  type LocalMove, type LocalOrderIntent, type OrderIntent, type OrderRequest, type OrderRevision, type OrderSave,
} from './campaign-cv-draft';
import { createContactNotices, type ContactAccess } from './document-contact-notices';

type Options = {
  initial: DraftView;
  focusOnMount?: boolean;
  service: CvDraftService;
  receipts?: SavedCvReceipts;
  onGraphicalHistory?: (file: GraphicalFileReference) => void;
  contactDetails?: ContactAccess;
  onBack: () => void;
  backLabel?: string;
  earlierFile?: SavedDocument;
  makeId: () => string;
  announce?: (text: string) => StatusPublication | void;
  appStatus?: HTMLElement;
  appStatusPublication?: () => AppStatusPublication | undefined;
  correctSource?: OpenCareerProfile;
  workspace?: CvDraftWorkspace;
  reviewIsValid: (value: MaterialReview) => boolean;
  verifyRestoreSources?: (original: MaterialReview) => Promise<boolean>;
  readEarlierSection?: (operation: MaterialOperation) => Promise<MaterialReview | undefined>;
  documentIsValid: (value: SavedDocument, review: MaterialReview) => boolean;
};

/** Why a change of contact details was refused before it was recorded. */
const contactStageRefusals: Record<string, string> = {
  contact_details_changed: 'Your saved contact details changed again, so the CV was not changed. Check them and choose Use my new contact details again.',
  contact_details_unreadable: 'Kareero could not read your contact details, so the CV was not changed.',
  too_long_with_contact_details: 'This CV is too long with your new contact details, so it was not changed. Shorten your contact details in Career profile, or leave out a section, then try again.',
};
type ReadReflow = { keepVisible?: boolean; waitingCheck?: OrderRequest };
type SaveControlIdentity = Pick<OrderRequest, 'binding' | 'parent' | 'order'> & { generation: number };
type OrdinarySaveEntry = { trigger: HTMLButtonElement; section: HTMLElement; request: OrderRequest; parent: OrderRevision; generation: number };
type SavingOrderCue = { state: 'saving'; request: OrderRequest; root: MaterialOperation; parent: OrderRevision;
  operation: PendingOrder; digest?: string };
type SavedOrderCue = { state: 'saved'; request: OrderRequest; root: MaterialOperation; revision: OrderRevision };

export function moveCvSection(order: FactReference[], moved: FactReference, next: FactReference[]) {
  if (!validOrder(order) || !validOrder([moved]) || !validOrder(next) ||
      !order.some(ref => sameSection(ref, moved)) || sameOrder(next, order) || !sameGroups(order, next) ||
      !sameOrder(withoutSection(next, moved), withoutSection(order, moved))) return null;
  return { order: structuredClone(next), undo: { id: moved.id, order: structuredClone(order) } };
}

function sameLocalDraft(intent: LocalOrderIntent, view: DraftView) {
  return sameValue(intent.binding, view.binding) && exactOperation(intent.parent, view.head.operation)
    && (intent.root === undefined ? intent.moves === undefined && intent.priorOrders === undefined : exactOperation(intent.root, view.root));
}

function validLocalOrder(intent: LocalOrderIntent, view: DraftView) {
  const { order, moves, omission, restoredSection: restored } = intent;
  const saved = view.head.order;
  if (!sameLocalDraft(intent, view) || !validOrder(order) || (moves !== undefined && !Array.isArray(moves))) return false;
  if (intent.priorOrders !== undefined) {
    const original = view.review.draft.sectionMembership?.original;
    if (!original || !Array.isArray(intent.priorOrders) || intent.priorOrders.some(prior =>
      !validOrder(prior) || prior.length < 2 || !prior.every(ref => original.some(item => sameSection(item, ref))))) return false;
  }
  if (omission) {
    if (restored || !validOrder([omission.target]) || !validOrder(omission.orderAtOmission)
        || !sameGroups(omission.orderAtOmission, saved) || !saved.some(ref => sameSection(ref, omission.target))
        || !sameGroups(order, withoutSection(saved, omission.target))) return false;
  } else if (restored) {
    if (!validOrder([restored]) || !view.review.draft.sectionMembership?.omitted.some(block => sameSection(block.source, restored))
        || !isSectionInsertion(saved, order, restored)) return false;
  } else if (!sameGroups(order, saved)) return false;

  // Earlier moves can precede an omission. Only the later moves use the changed set of sections.
  let membershipChanged = false;
  for (const move of moves ?? []) {
    if (!move || !validOrder(move.order) || !move.order.some(ref => ref.id === move.id)) return false;
    if (sameGroups(move.order, saved)) {
      if (membershipChanged) return false;
    } else {
      if (!sameGroups(move.order, order) || (restored && !isSectionInsertion(saved, move.order, restored))) return false;
      membershipChanged = true;
    }
  }
  return true;
}

export function mountCampaignCvDraft(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument, service = options.service, binding = options.initial.binding;
  let mountedSection: HTMLElement | null = null;
  let layoutVisit: ReturnType<typeof mountCvLayoutComparison> | null = null;
  let renderGeneration = 0;
  const releaseKeys = watchCvDecisionKeys(host, () => mountedSection, () => !!filePending || saveRead?.keepsOrderReader === true);
  const actionsFor = new WeakMap<HTMLButtonElement, { action(trigger: HTMLButtonElement): void; disabled(): boolean }>();
  const saveControlIdentity = new WeakMap<HTMLButtonElement, SaveControlIdentity>();
  const controlIdentity = new WeakMap<HTMLElement, OrderRequest | FactReference | ExportReference>();
  const receiptActions = new WeakMap<HTMLElement, ExportReceipt>();
  let removeFinishedCheck: (() => void) | undefined;
  let fitLaterOrderReader = false;
  type WordingPosition = ReturnType<ReturnType<typeof watchSaveRead>['takeWordingPosition']>;
  let laterWordingPosition: { request: OrderRequest; position: NonNullable<WordingPosition> } | undefined;
  let drag: ReturnType<typeof attachSectionDrag> | undefined;
  let wordingEditor: ReturnType<typeof mountCampaignCvWordingEditor> | null = null;
  let releaseWordingLeave: (() => void) | undefined;
  let view = options.initial, order = [...view.head.order];
  let retainedSaves = [...view.requests.saves], nextSave = view.requests.nextBefore;
  let savesOpen = false, readingSaves = false;
  let pageRead: ReturnType<typeof watchSaveRead> | undefined;
  let saveRead: ReturnType<typeof watchSaveRead> | undefined;
  let saveReadRequest: OrderRequest | undefined;
  let refusedProposal: OrderRequest | undefined;
  const recovery = sectionRecovery(view, options.workspace);
  const inconsistent = retainedSaves.some(save => !recovery.accepts(save));
  let conflictingHistory = !validDraftSaveHistory(view, retainedSaves) || !recovery.consistent(view, view.requests);
  if (inconsistent || conflictingHistory) {
    retainedSaves = []; nextSave = null;
  } else {
    recovery.recordHistory(view, view.requests);
    retainedSaves.forEach(save => recovery.observe(save, view));
  }
  const first = retainedSaves[0];
  const firstPending = first && recovery.pending.get(first.request.requestId);
  let pending: PendingOrder | null = inconsistent ? null
    : (firstPending && !recovery.choseOrder(firstPending, view) && !passedDetailsChange(firstPending.request, view) ? firstPending : null) ??
    Array.from(recovery.pending.values()).find(item => changesMembership(item.request.intent)) ?? null;
  if (pending && exactOperation(view.head.operation, pending.request.parent)) order = [...pending.request.order];
  function localPendingOmission(request: OrderRequest): LocalOmission | undefined {
    return request.intent.kind === 'omit_section' && exactOperation(view.head.operation, request.parent)
      ? { target: request.intent.target, orderAtOmission: [...view.head.order] } : undefined;
  }
  let omission = pending ? localPendingOmission(pending.request) : undefined;
  const savedBlock = (target: FactReference) =>
    view.review.draft.sectionMembership?.omitted.find(block => sameSection(block.source, target));
  function pendingRestoration(request: OrderRequest) {
    return request.intent.kind === 'restore_section' && exactOperation(view.head.operation, request.parent)
      && savedBlock(request.intent.target) && isSectionInsertion(view.head.order, request.order, request.intent.target)
      ? request.intent.target : undefined;
  }
  let restoration = pending ? pendingRestoration(pending.request) : undefined;
  let checkingRestoreSources = false;
  let restoreSourceRead: ReturnType<typeof watchSaveRead> | undefined;
  let deferredRestore: AbortController | undefined;
  let previewOmissionUndo = false;
  const retainedOrder = options.workspace?.orderIntent(binding);
  let readingOverLocalMoves = false;
  let moves: LocalMove[] = [];
  let priorOrders: FactReference[][] = [];
  if (retainedOrder && validLocalOrder(retainedOrder, view)) {
    const local = structuredClone(retainedOrder);
    priorOrders = local.priorOrders ?? [];
    // An older request may only have become visible after a local Move.
    // Keep that edit independently of the pending request being read.
    if (recovery.holdsEdits() && local.moves?.length) pending = null;
    if (!pending) {
      order = local.order; moves = local.moves ?? [];
      omission = local.omission; restoration = local.restoredSection;
    }
  }
  let savedOrderChanged = false;
  let advisory: OrderAdvisory | null = null;
  let sectionComparison: SectionComparison | undefined;
  let orderComparison: { head: OrderRevision; ready: boolean } | undefined;
  let busy = false, disposed = false, confirming = false, refreshRequired = inconsistent;
  let checkingFromContinue = false;
  let unsettledHeadReceipt: OrderRevision | null = null;
  let operationMessage = 0, pageMessage = '';
  let orderProgress: StatusPublication | void;
  let ordinaryOrderCue: SavingOrderCue | SavedOrderCue | undefined;
  let reviewingFile = false;
  let reviewMessageAtAction = false, quietFileResult = false;
  let fileProgress: StatusPublication | void;
  let showFileReviewInPlace: ((ownsFocus: boolean) => void) | undefined;
  let updatePlainFile: ((input: ExportReference, state: 'working' | 'unknown' | 'saved',
    from: 'save-file' | 'file-check', reveal: boolean) => boolean) | undefined;
  let pendingReviewCleanup: AbortController | undefined;
  let deferredFile: AbortController | undefined;
  const filePointer = watchCvFilePointer(doc);
  let fileReader: ReturnType<typeof watchCvFileReader> | undefined;
  let retainedRead: ReturnType<typeof watchCvFileReader> | undefined;
  const savedFileMessage = 'CV file saved on this device.';
  const pendingFileMessage = 'An earlier file save is unconfirmed. Its original receipt is available in document review history when confirmed.';
  const unconfirmedFile = 'This file save is unconfirmed. Check this file save for its receipt.';
  const unconfirmedFileDescription = 'Unconfirmed. Recheck this saved file in Document review history.';
  const exportReference = (): ExportReference => ({ binding, revision: view.head.operation });
  const pendingMembershipFile = () => view.review.draft.sectionMembership && view.review.state === 'save_pending'
    ? exportReference() : null;
  const pendingOrdinaryFile = () => !view.review.draft.sectionMembership && view.review.state === 'save_pending' &&
    view.review.document === null ? structuredClone(exportReference()) : null;
  let fileReview: MaterialReview | null = null, filePending: ExportReference | null = pendingMembershipFile();
  // An observed pending save of the displayed revision does not own this
  // editor's working order or wording, unlike a Save initiated in this visit.
  let retainedFilePending = pendingOrdinaryFile();
  let retainedFileFeedback = 'Check the original file save.';
  let fileFeedback = unconfirmedFile;
  let checkedReceipt = !inconsistent && !pending && first && first.outcome.state !== 'pending' ? first : null;
  let savedFile: SavedDocument | null = view.review.document;
  let recordedFileOnly = false;
  let confirmedFile: ExportReceipt | null = null;
  // Remember only verified versions in this editor. A later passive read
  // cannot withdraw an existing file or assign it to a different revision.
  const knownFiles = new Map<string, { revision: OrderRevision; document: SavedDocument }>();
  function acceptFileVersion(revision: OrderRevision, document: SavedDocument | null, remember = true) {
    const id = revision.operation.operationId, known = knownFiles.get(id);
    if (!document) return !known;
    const metadata = { ...document, duplicateOf: document.duplicateOf ?? null };
    if (known) return sameValue(known.revision, revision) && sameValue(known.document, metadata);
    if (!distinctGeneratedVersion(document, knownFiles.values())) return false;
    if (remember) knownFiles.set(id, structuredClone({ revision, document: metadata }));
    return true;
  }
  acceptFileVersion(view.head, savedFile);

  function retireOrdinaryReview() {
    // Undo can restore the same sequence, but a real edit ended this review.
    if (fileReview?.state === 'reviewed' && !view.review.draft.sectionMembership && !savedFile) fileReview = null;
  }

  function readFileState() {
    retireRetainedRead();
    fileReview = null;
    if (confirmedFile && (!exactOperation(confirmedFile.revision, view.head.operation) ||
        !options.documentIsValid(confirmedFile.document, view.review))) confirmedFile = null;
    savedFile = confirmedFile?.document ?? view.review.document;
    recordedFileOnly = false;
    filePending = savedFile ? null : pendingMembershipFile();
    retainedFilePending = savedFile ? null : pendingOrdinaryFile() ??
      (exactExport(retainedFilePending, exportReference()) ? retainedFilePending : null);
    retainedFileFeedback = 'Check the original file save.';
    fileFeedback = unconfirmedFile;
  }
  const terminalSaves = new Map<string, OrderSave>();
  // Check can see a later head before the draft is refreshed. Selecting an
  // older request changes the question but cannot erase that observation.
  const observedHeads = new Map<number, OrderRevision>();
  let message = pending ? changesMembership(pending.request.intent) ? 'Section save unconfirmed.'
    : pending.request.intent.kind === 'use_details' ? 'A change of contact details is unconfirmed. Check this save to recover its result.'
    : 'An order save is unconfirmed. Check this save to recover its result.' : filePending ? fileFeedback : '';
  let summaryMessage: string | undefined;
  let wordingResult: { target: ParagraphTarget; alreadyAnnounced: boolean } | undefined;
  const feedback = createCvOrderFeedback(host,
    section => !disposed && !wordingEditor && section === mountedSection, options.announce);
  let orderMessage = false;
  let orderDecisionDestination: 'result' | 'kept' | 'order-check' | undefined;
  let checkFeedback = !!pending && changesMembership(pending.request.intent);
  const record = (text: string, summary?: string, wording?: typeof wordingResult) => {
    ordinaryOrderCue = undefined;
    fileProgress?.retire?.();
    fileProgress = undefined;
    reviewMessageAtAction = quietFileResult = false;
    orderMessage = false;
    orderDecisionDestination = undefined;
    checkFeedback = false;
    operationMessage++;
    message = text;
    summaryMessage = summary;
    wordingResult = wording;
    pageMessage = '';
  };
  const say = (text: string, summary?: string, wording?: typeof wordingResult) => {
    record(text, summary, wording);
    if (!wording?.alreadyAnnounced) return options.announce?.(text);
  };
  function sayCheck(text: string, owned = true) {
    const publication = owned ? say(text) : record(text);
    checkFeedback = true;
    return publication;
  }
  function retireOrderProgress(progress = orderProgress) {
    if (orderProgress !== progress) return;
    orderProgress = undefined;
    progress?.retire();
  }
  function finishOrderProgress(retain?: (progress: StatusPublication) => boolean) {
    const progress = orderProgress;
    const current = progress?.current() !== false;
    if (!current) feedback.retire();
    if (progress && (!current || !retain?.(progress))) retireOrderProgress(progress);
    return current;
  }
  const reportOrder = (text: string, input: CvOrderOutcome, paint: () => void, publish = feedback.begin(),
    local?: { announcement: string; summary?: string }) => {
    record(text, local?.summary);
    orderMessage = true;
    checkFeedback = !local && !['moved', 'undone', 'canceled', 'unchanged'].includes(input.outcome);
    const generation = operationMessage;
    paint();
    if (mountedSection && operationMessage === generation) publish(mountedSection, input, local?.announcement ?? text);
  };
  const sayFile = (text: string) => { fileFeedback = text; return say(text); };
  function retireRetainedRead() {
    const read = retainedRead;
    retainedRead = undefined;
    read?.dispose();
  }
  const focused = () => doc.activeElement instanceof HTMLElement && mountedSection?.contains(doc.activeElement)
    ? doc.activeElement.dataset.cvFocus : undefined;
  const normalizeLabel = (label: string) => label.normalize().trim().replace(/\s+/g, ' ');
  const shortLabel = (text: string, limit: number) => {
    const characters = Array.from(text);
    return characters.length <= limit ? text : `${characters.slice(0, limit - 1).join('').trimEnd()}…`;
  };
  const facts = (view.membershipRoot ?? view.review).draft.facts.map(fact => {
    const [first, ...later] = fact.contribution.split('\n').map(normalizeLabel).filter(Boolean);
    return { ...fact, primary: shortLabel(first ?? 'Confirmed fact', 48),
      passages: later.map(line => shortLabel(line, 32)), shortSource: normalizeLabel(fact.source) };
  });
  const stableIds = facts.map(fact => fact.id).sort();
  const labels = facts.map(fact => {
    const source = fact.shortSource;
    const distinct = source.length > 0 && Array.from(source).length <= 28 && facts.every(other => other === fact ||
      other.primary.toLowerCase() !== fact.primary.toLowerCase() || other.shortSource.toLowerCase() !== source.toLowerCase());
    return { ...fact, bySource: distinct, cue: distinct ? source : `Section ${stableIds.indexOf(fact.id) + 1}` };
  });
  const composed = labels.map(fact => {
    const siblings = labels.filter(other => other !== fact && other.primary.toLowerCase() === fact.primary.toLowerCase());
    if (!siblings.length) return fact.primary;
    // Prefer a recognizable passage. Compare the actual short forms so a
    // common prefix never makes two different sections sound identical.
    const passage = fact.passages.find(line => line.toLowerCase() !== fact.primary.toLowerCase() && siblings.every(other =>
      other.passages.every(wording => wording.toLowerCase() !== line.toLowerCase())));
    if (passage) return `${fact.primary} · ${passage}`;
    return fact.bySource ? `${fact.primary} · ${fact.cue}` : `${fact.cue} · ${fact.primary}`;
  });
  const actionNames = composed.map((name, index) => {
    const { cue } = labels[index];
    return name === cue || name.endsWith(` · ${cue}`) || name.startsWith(`${cue} · `) ? name : `${name} · ${cue}`;
  });
  // A separator may be part of the wording or source itself. Check both
  // final forms across the root, including sections currently omitted.
  const collide = [composed, actionNames].some(names =>
    new Set(names.map(name => name.toLowerCase())).size !== names.length);
  const labelFor = ({ id, revision }: FactReference, names = composed) => {
    const index = labels.findIndex(fact => fact.id === id && fact.revision === revision);
    if (index < 0) return 'Confirmed fact';
    return collide ? `Section ${stableIds.indexOf(id) + 1} · ${names[index]}` : names[index];
  };
  const actionCue = (reference: FactReference) => labelFor(reference, actionNames);
  // Opener names describe immutable occurrences, independent of the headings
  // used by Move, Omit and Restore. Reserve the complete root's section cues,
  // including when their owners are currently omitted from the CV.
  const sectionName = ({ id }: FactReference) => `Section ${stableIds.indexOf(id) + 1}`;
  const withoutInvisibleNameCharacters = (name: string) => name.replace(/[\p{Default_Ignorable_Code_Point}\p{Cf}\u2800]/gu, '');
  const nameKey = (name: string) => {
    // Invisible characters cannot distinguish two painted names. Compare the
    // raw source before whitespace folding (which also treats BOM as space).
    const visible = normalizeLabel(withoutInvisibleNameCharacters(name));
    const printable = normalizeLabel(visible.replace(/\p{Cc}/gu, ''));
    // Fold each scalar independently to avoid contextual final sigma and
    // include expanding case pairs such as both sharp s forms. Dotless i
    // remains distinct under default (non-Turkic) caseless matching.
    return Array.from(printable.normalize('NFD'), character => {
      const lower = character.toLowerCase();
      return lower === '\u0131' ? lower : lower.toUpperCase().toLowerCase();
    }).join('').normalize();
  };
  const repeatedNames = (names: string[]) => {
    const seen = new Set<string>(), repeated = new Set<string>();
    for (const name of names) {
      if (seen.has(name)) repeated.add(name);
      seen.add(name);
    }
    return repeated;
  };
  const reservedNames = new Set(facts.map(fact => nameKey(sectionName(fact))));
  const sourceKeys = facts.map(fact => nameKey(fact.source));
  const repeatedSources = repeatedNames(sourceKeys);
  const editName = (ordinal: number, cue: string) => `Edit paragraph ${ordinal} · ${cue}`;
  const proposedOpeners = facts.map((fact, index) => {
    const source = fact.shortSource, key = sourceKeys[index];
    const readable = key.length > 0 && withoutInvisibleNameCharacters(fact.source) === fact.source && !/\p{Cc}/u.test(source);
    const distinct = readable && Array.from(source).length <= 48 && !reservedNames.has(key) && !repeatedSources.has(key);
    const section = sectionName(fact), cue = distinct ? source : section;
    const names = fact.contribution.split('\n').filter(line => line.trim())
      .map((_line, index) => nameKey(editName(index + 1, cue)));
    return { fact, section, cue, names };
  });
  const repeatedActions = repeatedNames(proposedOpeners.flatMap(item => item.names));
  const openerCues = proposedOpeners.map(({ fact, section, cue, names }) => ({
    fact, section, cue: names.some(name => repeatedActions.has(name)) ? section : cue,
  }));
  const sourceCue = (reference: FactReference) => {
    const fact = labels.find(item => sameSection(item, reference));
    const label = labelFor(reference);
    if (!fact) return label;
    const source = fact.shortSource;
    return `${label}${label.endsWith(` · ${source}`) ? '' : ` · ${fact.source}`} · Revision ${reference.revision}`;
  };
  const draftAllows = (intent: OrderIntent, parent: OrderRevision, next: FactReference[]) => {
    if (intent.kind === 'restore_section') {
      return exactOperation(parent.operation, view.head.operation) && !!savedBlock(intent.target) &&
        isSectionInsertion(parent.order, next, intent.target);
    }
    if (intent.kind === 'restore') {
      return !!view.previous && exactOperation(parent.operation, view.head.operation) &&
        exactOperation(view.previous.operation, intent.revision) && sameOrder(view.previous.order, next) &&
        sameGroups(parent.order, next);
    }
    if (intent.kind === 'reorder') return sameGroups(parent.order, next) &&
      (!view.head.sectionMembershipDigest || !!parent.sectionMembershipDigest);
    // New contact details keep the saved order.
    if (intent.kind === 'use_details') return exactOperation(parent.operation, view.head.operation) &&
      sameOrder(parent.order, next);
    if (!changesMembership(intent)) return false;
    const target = intent.target;
    return parent.order.some(ref => sameSection(ref, target)) && sameOrder(withoutSection(parent.order, target), next)
      && (next.length > 0 || !!view.review.draft.request.narrative);
  };
  const reapplyIntent = (request: OrderRequest): OrderIntent =>
    request.intent.kind === 'omit_section' || request.intent.kind === 'restore_section' ? request.intent : { kind: 'reorder' };
  function placement(references: FactReference[], index: number) {
    const left = references[index - 1], right = references[index + 1];
    const neighbors = [left && `after ${sourceCue(left)}`, right && `before ${sourceCue(right)}`].filter(Boolean).join(' and ');
    return `position ${index + 1} of ${references.length}${neighbors ? `, ${neighbors}` : ''}`;
  }
  function suggestedOrder(target: FactReference) {
    const block = savedBlock(target)!;
    const next = [...view.head.order];
    next.splice(restoredPosition(next, { target, orderAtOmission: block.orderAtOmission }), 0, target);
    return next;
  }
  function originalFileAgrees() {
    if (recordedFileOnly || (savedFile && savedFile.duplicateOf === undefined)) return false;
    const current = savedFile ? { ...view.review, state: 'saved' as const, document: savedFile } : view.review;
    return options.receipts?.agreesForComparison(current) !== false;
  }
  /** The revision at which a wording save was found which can still be saved. */
  let wordingWaiting: OrderRevision['operation'] | undefined;
  let readingWording = false;
  function comparisonHold() {
    if (retainedFilePending || retainedRead)
      return 'Check the earlier file save before comparing layouts. Find the confirmed receipt in Document review history.';
    // A request whose parent is no longer the saved revision can never be saved,
    // so the layouts are not held for it.
    const waiting = [...pending ? [pending] : [], ...recovery.heldOrders(view)]
      .some(item => exactOperation(view.head.operation, item.request.parent));
    if (waiting || filePending || unsettledHeadReceipt) return 'Check the earlier save before comparing layouts.';
    if (wordingWaiting && exactOperation(view.head.operation, wordingWaiting))
      return 'Check saved CV wording before comparing layouts.';
    if (!originalFileAgrees())
      return 'Recheck the file in Document review history before comparing layouts.';
    // A cold read can still describe a pending claim after Check has recovered
    // the exact receipt. A receipt for any other head cannot release the hold.
    const claimed = fileReview?.state === 'save_pending' || view.review.state === 'save_pending';
    if (claimed && !(confirmedFile && savedFile && exactExport(confirmedFile, exportReference()) &&
        exactOperation(confirmedFile.origin.review, view.head.operation) && sameValue(confirmedFile.document, savedFile)))
      return 'Check the earlier file in Document review history before comparing layouts.';
    if (conflictingHistory || refreshRequired || view.review.state === 'file_unavailable' || view.review.state === 'file_unconfirmed')
      return 'Refresh the saved CV draft before comparing layouts.';
    if (nextSave || readingSaves) return 'Finish checking the CV saves before comparing layouts.';
    if (dirty() || omission || restoration || readingOverLocalMoves) return 'Save or undo your section changes to compare the saved revision.';
    if (workingOnCv() || reviewingFile || checkingFromContinue) return 'Finish the current check before comparing layouts.';
    return '';
  }
  function compareLayouts(opener: HTMLButtonElement, update: () => void) {
    const original = mountedSection, preview = service.previewLayout;
    if (!original || !preview || layoutVisit || !original.contains(opener)) return;
    if (comparisonHold()) { update(); return; }
    if (!service.wording) { openLayouts(original, preview, opener); return; }
    if (readingWording) return;
    // A wording save which can still be saved holds the layouts back, and only
    // the draft's latest one can be in that state.
    readingWording = true;
    const revision = view, focused = doc.activeElement;
    void service.wording.latest(binding).then(reply => reply.ok ? reply.value : null, () => null).then(latest => {
      readingWording = false;
      // Nothing opens over whatever the person has moved on to.
      if (disposed || view !== revision || wordingEditor || mountedSection !== original || !opener.isConnected ||
          doc.activeElement !== focused) return;
      if (latest?.outcome.state === 'pending' && exactOperation(view.head.operation, latest.wording.request.parent)) {
        wordingWaiting = latest.wording.request.parent;
        update();
        options.announce?.(comparisonHold());
        return;
      }
      if (!comparisonHold()) openLayouts(original, preview, opener);
      else update();
    });
  }
  function openLayouts(original: HTMLElement, preview: NonNullable<CvDraftService['previewLayout']>, opener: HTMLButtonElement) {
    if (layoutVisit || !original.contains(opener)) return;
    const position = captureDocumentScroll(doc);
    const revision = view;
    original.hidden = true;
    original.inert = true;
    const unchanged = options.receipts?.watchOriginal(revision.review.operation.operationId);
    const originalCurrent = () => originalFileAgrees() && (!unchanged || unchanged());
    const visit = mountCvLayoutComparison(host, {
      draft: revision,
      async preview(source, layout) {
        const unavailable = { ok: false, reason: 'unavailable' } as const;
        if (!originalCurrent()) return unavailable;
        const result = await preview(source, layout);
        return originalCurrent() ? result : unavailable;
      },
      graphicalFile: service.graphicalFile, originalFile: savedFile && structuredClone(savedFile), originalCurrent,
      makeId: options.makeId, onHistory: options.onGraphicalHistory,
      active: () => !disposed && mountedSection === original && original.parentElement === host && view === revision,
      back() {
        if (layoutVisit !== visit) return;
        const restore = visit.ownsFocus() && doc.hasFocus();
        visit.dispose();
        layoutVisit = null;
        original.hidden = false;
        original.inert = false;
        if (restore && opener.isConnected) {
          position.restore();
          focusWorkspaceControl(opener);
        }
      },
    });
    layoutVisit = visit;
    visit.focus();
  }
  function canMove(index: number, step: -1 | 1) {
    const neighbor = order[index + step];
    return !!neighbor && (!restoration || sameSection(order[index], restoration) || sameSection(neighbor, restoration));
  }
  const dirty = () => !sameOrder(order, view.head.order);
  const contactNotices = createContactNotices({
    access: options.contactDetails,
    mark: (control, name) => { control.dataset.cvFocus = name; },
    active: () => !disposed,
  });
  const workingOnCv = () => busy || checkingRestoreSources ||
    confirming || refreshRequired || !!filePending || !!wordingEditor || !!layoutVisit;
  const editsHeld = () => workingOnCv() || !!pending || recovery.holdsEdits();
  const membershipHeld = () => conflictingHistory || !!nextSave || recovery.heldOrders(view).length > 0;
  // The ordinary submission outlives its announcement and reader. The
  // operation, ordered references and admitted digest identify it throughout.
  function savingOrderCue() {
    const cue = ordinaryOrderCue;
    if (cue?.state !== 'saving' || pending !== cue.operation || !sameValue(cue.operation.request, cue.request) ||
        !sameValue(cue.operation.parent, cue.parent) || cue.operation.digest !== cue.digest ||
        !sameValue(view.binding, cue.request.binding) || !exactOperation(view.root, cue.root) ||
        !sameOrder(order, cue.request.order)) return;
    return cue;
  }
  function savedOrderCue() {
    const cue = ordinaryOrderCue;
    if (cue?.state !== 'saved' || pending || refreshRequired || conflictingHistory ||
        !sameValue(view.binding, cue.request.binding) || !exactOperation(view.root, cue.root) ||
        !sameValue(view.head, cue.revision) || !sameOrder(order, cue.request.order)) return;
    return cue;
  }
  const maySubmit = (operation: PendingOrder) => recovery.pending.get(operation.request.requestId) === operation &&
    !operation.recorded && !terminalSaves.has(operation.request.requestId) &&
    (changesMembership(operation.request.intent) ? !conflictingHistory : !recovery.holdsEdits());
  const mayPrepare = () => !readingOverLocalMoves && !nextSave && !filePending && !conflictingHistory &&
    recovery.heldOrders(view).length === 1 && !!sectionComparison?.proposal;
  const conflict = () => pending && advisory?.head && !exactOperation(advisory.head.operation, pending.request.parent) ? advisory.head : null;
  const selectedSave = () => pending?.request.requestId ?? checkedReceipt?.request.requestId;
  const retainedWords = (request: OrderRequest) => request.intent.kind === 'use_details'
    ? 'Your change of contact details is retained.' : 'Your intended order is retained.';
  const checkingWords = (request: OrderRequest) => request.intent.kind === 'use_details'
    ? 'Checking the change of contact details…' : 'Checking the saved order…';
  const passedWords = 'The CV was saved again after this change of contact details, so it holds no other change back.';
  // A change of contact details which the CV has passed can never be saved, so
  // the page lets go of it as soon as it knows, whether or not a check answers.
  function releasePassedChange(operation: PendingOrder | null) {
    if (!operation || pending !== operation || !passedDetailsChange(operation.request, view)) return false;
    pending = null; advisory = null; readingOverLocalMoves = false;
    return true;
  }
  const selectingHeld = () => busy || checkingRestoreSources || confirming || !!filePending || (pending ? !pending.digest && !changesMembership(pending.request.intent) : dirty());

  function saveStatus(save: OrderSave) {
    if (save.request.intent.kind === 'use_details') switch (save.outcome.state) {
      case 'pending': return 'Pending change of contact details';
      case 'committed': return `Saved revision ${save.outcome.revision.ordinal} with changed contact details`;
      case 'unchanged': return `Contact details unchanged at revision ${save.outcome.revision.ordinal}`;
      case 'refused': return 'Change of contact details refused';
    }
    switch (save.outcome.state) {
      case 'pending': return recovery.kept(save, view) ? 'Earlier proposal · kept saved CV' : 'Pending order';
      case 'committed': return `Saved revision ${save.outcome.revision.ordinal}`;
      case 'unchanged': return `Order unchanged at revision ${save.outcome.revision.ordinal}`;
      case 'refused': return 'Order refused';
    }
  }

  // Resolve both ends independently so a backward range can span a heading, words and source note.
  function retainDraftSelection(moving = false) {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed || !selection.rangeCount || !mountedSection) return;
    const keyFor = (element: HTMLElement) =>
      element.dataset.cvText ?? element.dataset.cvParagraph ?? element.dataset.cvFocus;
    const range = selection.getRangeAt(0);
    const list = mountedSection.querySelector<HTMLOListElement>('.campaign-cv-sections');
    const rowsIn = (section: HTMLElement) => [...section.querySelectorAll<HTMLElement>('.campaign-cv-sections > li')];
    const included = (rows: HTMLElement[], span: Range) => rows.filter(row => span.intersectsNode(row)).map(keyFor);
    const rows = rowsIn(mountedSection), selected = included(rows, range);
    const listEdge = selection.anchorNode === list || selection.focusNode === list;
    const words = selection.toString();
    const before = { rows: selected, order: rows.map(keyFor), text: words };
    const endpoint = (node: Node | null, offset: number) => {
      if (!node || !mountedSection?.contains(node)) return;
      const element = node instanceof HTMLElement ? node : node.parentElement;
      if (!element || (node !== element && (element.childNodes.length !== 1 || node.nodeType !== Node.TEXT_NODE))) return;
      // At an OL boundary, remember the actual selected row and its edge,
      // independent of its position. The range identifies the edge for either
      // selection direction, including keyboard Move, Omit and both Undos.
      if (element === list && node === element) {
        const edge = range.startContainer === node && range.startOffset === offset ? 0 : 1;
        const row = element.children[offset - edge] as HTMLElement | undefined;
        if (row?.tagName === 'LI') return { key: keyFor(row), edge, offset, text: row.textContent, inText: false };
      }
      const key = keyFor(element);
      if (key) return { key, offset, text: node.textContent, inText: node !== element };
    };
    const anchor = endpoint(selection.anchorNode, selection.anchorOffset);
    const end = endpoint(selection.focusNode, selection.focusOffset);
    if (!anchor || !end) return;
    // A single paragraph keeps its identity and complete wording even when
    // Omit or Undo moves it between the ordered list and omitted sections.
    const paragraphKey = selection.anchorNode === selection.focusNode && anchor.inText
      ? selection.anchorNode?.parentElement?.dataset.cvParagraph : undefined;
    const uniqueParagraph = paragraphKey && [...mountedSection.querySelectorAll<HTMLElement>('[data-cv-paragraph]')]
      .filter(item => item.dataset.cvParagraph === paragraphKey).length === 1;
    return (section: HTMLElement) => {
      const candidates = [...section.querySelectorAll<HTMLElement>('[data-cv-text], [data-cv-paragraph], [data-cv-focus]')];
      const nextList = section.querySelector<HTMLOListElement>('.campaign-cv-sections'), nextRows = rowsIn(section);
      // Undo can return a selection wholly inside omitted sections to the
      // list. Even an empty original row set is part of the proof when the
      // list changes. Keep ordinary non-list redraws as before.
      const guarded = moving || listEdge || !sameValue(before.order, nextRows.map(keyFor)) ? before : undefined;
      const paragraphs = paragraphKey ? candidates.filter(item => item.dataset.cvParagraph === paragraphKey) : [];
      const paragraph = uniqueParagraph && paragraphs.length === 1 ? paragraphs[0] : undefined;
      const resolve = (point: typeof anchor) => {
        if (paragraphKey) {
          const node = paragraph?.firstChild;
          return paragraph?.childNodes.length === 1 && node?.nodeType === Node.TEXT_NODE && node.textContent === point.text
            ? { node, offset: point.offset } : undefined;
        }
        const matches = candidates.filter(item => keyFor(item) === point.key && item.textContent === point.text
          && (point.edge !== undefined ? item.tagName === 'LI' && item.parentElement === nextList
            : point.inText ? item.childNodes.length === 1 && item.firstChild?.nodeType === Node.TEXT_NODE
            : point.offset <= item.childNodes.length));
        const element = guarded && matches.length !== 1 ? undefined : matches[0];
        if (point.edge !== undefined && element?.parentElement) {
          const node = element.parentElement;
          return { node, offset: [...node.children].indexOf(element) + point.edge };
        }
        const node = point.inText ? element?.firstChild : element;
        return node && { node, offset: point.offset };
      };
      const first = resolve(anchor), last = resolve(end);
      if (!first || !last) {
        if ((paragraphKey || guarded) && !selection.isCollapsed && selection.rangeCount &&
            selection.getRangeAt(0).intersectsNode(section)) selection.removeAllRanges();
        return;
      }
      selection.setBaseAndExtent(first.node, first.offset, last.node, last.offset);
      if (paragraphKey ? selection.toString() !== words : guarded &&
          (selection.toString() !== guarded.text || !sameValue(included(nextRows, selection.getRangeAt(0)), guarded.rows))) {
        selection.collapse(last.node, last.offset);
      }
    };
  }

  function keepOrderReader(root: HTMLElement, nextRoot: HTMLElement, active: HTMLElement, next: HTMLElement) {
    const activeReceipt = receiptActions.get(active);
    if (activeReceipt !== receiptActions.get(next)) return;
    const original = activeReceipt ? active.parentElement! : active;
    const proposed = activeReceipt ? next.parentElement! : next;
    const pairs: [HTMLElement, HTMLElement][] = [[original, proposed]];
    for (let old = original, fresh = proposed; old !== root || fresh !== nextRoot;) {
      const oldParent = old.parentElement, newParent = fresh.parentElement;
      if (!oldParent || !newParent || old === root || fresh === nextRoot || oldParent.tagName !== newParent.tagName ||
          oldParent.dataset.cvText !== newParent.dataset.cvText) return;
      pairs.push([oldParent, newParent]);
      old = oldParent; fresh = newParent;
    }
    if (!activeReceipt) {
      if (active.tagName !== next.tagName || active.dataset.cvText !== next.dataset.cvText) return;
      if (active instanceof HTMLButtonElement && next instanceof HTMLButtonElement) {
        const action = actionsFor.get(next);
        if (action) actionsFor.set(active, action); else actionsFor.delete(active);
        const saveIdentity = saveControlIdentity.get(next);
        if (saveIdentity) saveControlIdentity.set(active, saveIdentity); else saveControlIdentity.delete(active);
      }
      if (active.textContent !== next.textContent) active.replaceChildren(...next.childNodes);
    }
    // Keep only this reader's ancestor path. The current render supplies all
    // other children in their normal order. Never move a connected ancestor.
    for (let index = 1; index < pairs.length; index++) {
      const [child, nextChild] = pairs[index - 1], [parent, nextParent] = pairs[index];
      const siblings = [...nextParent.childNodes], slot = siblings.indexOf(nextChild);
      for (const node of [...parent.childNodes]) if (node !== child) node.remove();
      child.before(...siblings.slice(0, slot)); child.after(...siblings.slice(slot + 1));
    }
    for (const [old, fresh] of activeReceipt ? pairs.slice(1) : pairs) {
      for (const { name } of [...old.attributes]) if (!fresh.hasAttribute(name)) old.removeAttribute(name);
      for (const { name, value } of fresh.attributes) if (old.getAttribute(name) !== value) old.setAttribute(name, value);
    }
    return true;
  }

  function holdFinishedOrderCheck(check: HTMLElement, group: HTMLElement) {
    const lifetime = new AbortController();
    const { signal } = lifetime;
    let arriving: EventTarget | null = null;
    const remove = () => {
      lifetime.abort(); removeFinishedCheck = undefined;
      const next = doc.activeElement;
      const keep = !doc.hidden && next instanceof HTMLElement && group.parentElement === mountedSection && mountedSection?.contains(next) &&
        !group.contains(next) && doc.getSelection()?.isCollapsed && visibleMaterialFocus(next);
      group.remove();
      if (keep && next instanceof HTMLElement) keep(next);
    };
    function leave() {
      const next = doc.activeElement;
      if (signal.aborted || next === check) return;
      // WebKit can expose the body during a window switch or before the
      // next control receives focus. Neither proves departure from Check.
      if ((!next || next === doc.body) && (doc.hidden || !doc.hasFocus() ||
          arriving instanceof HTMLElement && arriving.isConnected)) return;
      remove();
    }
    check.addEventListener('blur', event => { arriving = event.relatedTarget; queueMicrotask(leave); }, { signal });
    doc.addEventListener('focusin', () => { arriving = null; leave(); }, { signal });
    removeFinishedCheck = () => { lifetime.abort(); removeFinishedCheck = undefined; };
  }

  function render(target?: string, onlyFrom?: string, initialFocus = false, recoveryFocus?: 'preserve' | 'reader' | 'reveal' | 'drop',
    orderSettlement?: OrderRequest, reflow?: ReadReflow, ordinaryOrderPosition = false, ordinarySaveEntry?: OrdinarySaveEntry,
    wordingPosition?: WordingPosition, steadyOrder = false, retireProgress?: () => void) {
    if (disposed || wordingEditor || (mountedSection && mountedSection.parentElement !== host)) return;
    // A replacement editor has its own connected file action. The prior
    // passive read cannot settle it, even for the same saved revision.
    retireRetainedRead();
    if (layoutVisit) {
      layoutVisit.dispose();
      layoutVisit = null;
      if (mountedSection) { mountedSection.hidden = false; mountedSection.inert = false; }
    }
    const generation = ++renderGeneration;
    drag?.dispose(); drag = undefined;
    removeFinishedCheck?.();
    feedback.clearCheckName();
    const active = host.isConnected && doc.hasFocus();
    const foreground = active && !doc.hidden;
    const scroll = recoveryFocus && recoveryFocus !== 'reveal' && (!orderSettlement || foreground)
      ? captureDocumentScroll(doc) : undefined;
    const old = active ? focused() : undefined;
    const returningToOrder = initialFocus && target === 'heading' &&
      doc.activeElement?.matches('[data-material-focus="open-cv-draft"]:focus-visible') &&
      Array.from(recovery.pending.values()).some(item => recovery.choseOrder(item, view));
    const focus = active && (initialFocus || old && (onlyFrom === undefined || old === onlyFrom)) ? target ?? old : old;
    // Editing controls, grip instructions and feedback can reflow above a
    // later reader. Only keep a fully visible, surviving control in view.
    const retainReader = recoveryFocus === 'reader' && old && old === focus && old !== 'file-check' &&
      old !== 'present-file' && !doc.hidden && doc.getSelection()?.isCollapsed && doc.activeElement instanceof HTMLElement
      ? visibleMaterialFocus(doc.activeElement) : undefined;
    pendingReviewCleanup?.abort();
    showFileReviewInPlace = undefined;
    updatePlainFile = undefined;
    const restoreSelection = retainDraftSelection(recoveryFocus === 'drop');
    const controlsHeldForReview: HTMLButtonElement[] = [];
    let section = doc.createElement('section');
    section.className = 'profile campaign-cv-draft';
    const text = (tag: 'p' | 'small' | 'span', value: string, identity?: string) => {
      const element = doc.createElement(tag); element.textContent = value;
      if (identity) element.dataset.cvText = identity;
      return element;
    };
    const heading = (tag: 'h1' | 'h2' | 'h3', title: string, key?: string, identity?: string) => {
      const element = doc.createElement(tag); element.textContent = title;
      if (key) { element.tabIndex = -1; element.dataset.cvFocus = key; }
      if (identity) element.dataset.cvText = identity;
      return element;
    };
    const button = (label: string, key: string, action: (trigger: HTMLButtonElement) => void, unavailable: boolean | (() => boolean) = false, name?: string) => {
      const control = doc.createElement('button');
      control.type = 'button'; control.className = 'button button-secondary';
      control.textContent = label; control.dataset.cvFocus = key;
      const disabled = typeof unavailable === 'function' ? unavailable : () => unavailable;
      const heldForReview = reviewingFile && !disabled() && key !== 'back' && key !== 'show-saves';
      if (heldForReview) controlsHeldForReview.push(control);
      if (disabled() || heldForReview) control.setAttribute('aria-disabled', 'true');
      if (name) control.setAttribute('aria-label', name);
      actionsFor.set(control, { action, disabled });
      control.onclick = event => {
        const current = actionsFor.get(control);
        if (!event.defaultPrevented && !layoutVisit && current && !current.disabled() && !control.hasAttribute('aria-disabled') &&
            !control.closest('[hidden], [inert]') && !disposed && mountedSection === section &&
            section.parentElement === host && section.contains(control)) current.action(control);
      };
      return control;
    };
    const source = view.review.draft.source, publication = binding.scope.publication.identity;
    const goalTitle = 'goalTitle' in source && typeof source.goalTitle === 'string' ? source.goalTitle : source.goalId;
    const resultHeading = heading('h2', source.listingTitle, 'result');
    section.append(heading('h1', 'Campaign CV draft', 'heading'),
      button(options.backLabel ?? 'Back to document preparation', 'back', () => {
        if (wordingEditor) wordingEditor.requestLeave(options.onBack); else options.onBack();
      }), resultHeading,
      text('p', `Goal ${goalTitle} · Opportunity ${publication.authority} / ${publication.tenant} / ${publication.postingId}`, 'draft-opportunity'),
      text('p', `${refreshRequired ? 'Last known revision' : 'Revision'} ${view.head.ordinal} · ${view.head.author} · Saved ${new Date(view.head.savedAt).toLocaleString()}`,
        `revision-${view.head.operation.operationId}`));
    if (options.earlierFile) section.append(text('p', `Earlier saved Word file: ${options.earlierFile.filename} · Version ${options.earlierFile.fileVersionId}`, 'earlier-file'));
    const keptOrder = orderDecisionDestination === 'kept';
    const besideTitle = keptOrder || orderDecisionDestination === 'result';
    const status = text(keptOrder ? 'span' : 'p', summaryMessage ?? message, keptOrder ? 'kept-order' : undefined);
    status.hidden = !message || message === pendingFileMessage;
    if (!options.announce && !quietFileResult && !orderMessage && !orderDecisionDestination && !wordingResult?.alreadyAnnounced &&
        message !== savedFileMessage) {
      const announcement = summaryMessage ? text('p', message) : status;
      announcement.setAttribute('role', 'status');
      if (announcement !== status) { announcement.className = 'visually-hidden'; section.append(announcement); }
    }
    const separateFileStatus = filePending && view.review.draft.sectionMembership && message !== fileFeedback;
    if ((!filePending || separateFileStatus) && !wordingResult) {
      status.className = 'feedback';
      // The goal and publication can fill the viewport at larger text sizes.
      // Keep this one outcome next to the destination of the explicit choice.
      if (keptOrder) {
        // A reader can skip the description of a heading on arrival. Read
        // the one visible decision inline, keeping the title as its name.
        const title = text('span', source.listingTitle, 'result');
        title.id = 'campaign-cv-kept-title';
        resultHeading.className = 'campaign-cv-kept-order';
        resultHeading.setAttribute('aria-labelledby', title.id);
        resultHeading.replaceChildren(title, ' ', status);
      } else if (besideTitle) resultHeading.after(status);
      else section.append(status);
    }
    if (refreshRequired || conflictingHistory) {
      if (conflictingHistory) section.append(text('p', 'Some CV saves do not match this draft. Refresh before changing sections.'));
      if (unsettledHeadReceipt) section.append(text('p', `Saved revision ${unsettledHeadReceipt.ordinal} confirmed. The current draft could not be refreshed.`));
      section.append(button('Refresh saved CV draft', 'refresh', () => void refreshHead('refresh'), () => busy));
    }

    // The name and details open the CV, ahead of its text.
    const documentContact = documentLines(view.review.draft).filter(line => line.provenance.kind === 'contact_details');
    documentContact.forEach((line, index) => {
      const fixed = text('p', line.text);
      fixed.className = 'profile-text'; fixed.dir = 'auto'; fixed.dataset.cvParagraph = `contact-${index + 1}`;
      section.append(fixed);
    });
    if (documentContact.length) section.append(text('small', 'Your contact details', 'source-contact'));
    section.append(contactNotices.node(doc, {
      key: view.head.operation.operationId, draft: view.review.draft,
      remedy: 'Save or undo your unfinished change to use them.',
      useNew: {
        held: () => editsHeld() || dirty() || !!omission || !!restoration,
        unfinished: () => dirty() || !!omission || !!restoration,
        run: block => void start(view.head.order, view.head, { kind: 'use_details', contactDetails: block }, 'contact-use'),
      },
    }));
    let narrativeOccurrence = 0;
    for (const paragraph of view.review.draft.paragraphs) {
      if (paragraph.provenance.kind !== 'narrative') continue;
      const fixed = text('p', paragraph.text);
      fixed.className = 'profile-text'; fixed.dataset.cvParagraph = `narrative-${paragraph.provenance.fileVersionId}-${++narrativeOccurrence}`;
      section.append(fixed, text('small', `Selected narrative · Version ${paragraph.provenance.fileVersionId}`, `source-${fixed.dataset.cvParagraph}`));
    }
    section.append(heading('h2', 'Fact sections', undefined, 'fact-sections'));
    if (savedOrderChanged && dirty() && !pending) {
      section.append(text('p', 'The saved order changed. Your unsaved order is shown below.', 'order-changed'));
    }
    const orderFlow = doc.createElement('div'); orderFlow.className = 'campaign-cv-order-flow';
    let groups = doc.createElement('ol'); groups.className = 'campaign-cv-sections'; groups.dataset.cvText = 'section-list';
    groups.setAttribute('role', 'list');
    if (order.length > 1) groups.classList.add('campaign-cv-spaced');
    const savedMembership = view.review.draft.sectionMembership;
    const wordingHeld = () => editsHeld() || !!omission || !!restoration;
    const submission = busy ? savingOrderCue() : undefined;
    const heldOrders = recovery.heldOrders(view);
    const onlySubmittingOrder = submission && heldOrders.length === 1 && heldOrders[0] === submission.operation;
    function membershipAction(owner: HTMLElement, action: HTMLButtonElement) {
      owner.append(action);
      if (!membershipHeld()) return;
      const explanation = conflictingHistory ? 'Choose Refresh saved CV draft to check which sections can change.'
        : nextSave ? 'Check earlier saves with Review CV saves, then More CV saves.'
        : onlySubmittingOrder ? 'This order is saving. Wait before changing sections.'
        : 'Check the unconfirmed save before changing sections.';
      const note = text('p', explanation, 'membership-reason-' + action.dataset.cvFocus);
      note.id = 'cv-save-required-' + action.dataset.cvFocus;
      action.setAttribute('aria-describedby', note.id);
      owner.append(note);
    }
    const comparisonId = 'campaign-cv-order-comparison';
    order.forEach((reference, index) => {
      const restored = restoration && sameSection(reference, restoration) ? savedBlock(reference) : undefined;
      const fact = (restored ? view.membershipRoot?.draft.facts : view.review.draft.facts)?.find(value => sameSection(value, reference));
      if (!fact) return;
      const item = doc.createElement('li'); item.className = 'profile-fact';
      item.dataset.cvText = `item-${fact.id}-${fact.revision}`;
      const label = labelFor(fact);
      const opener = openerCues.find(({ fact: source }) => sameSection(source, reference));
      item.append(heading('h3', label, `section-${fact.id}`, `heading-${fact.id}-${fact.revision}`));
      const position = `CV position ${index + 1}`;
      item.setAttribute('aria-label', position);
      // A labelled list item has one accessible rank. Its visual marker is
      // excluded from the accessibility tree and has no selectable text node.
      const marker = doc.createElement('span');
      marker.className = 'campaign-cv-position'; marker.dataset.cvPosition = position;
      marker.setAttribute('aria-hidden', 'true'); item.append(marker);
      if (service.wording && opener && opener.cue === opener.section &&
          label !== opener.section && !label.startsWith(`${opener.section} · `)) {
        const cue = text('span', opener.section, `opener-cue-${fact.id}-${fact.revision}`);
        cue.className = 'campaign-cv-opener-cue'; item.append(cue);
      }
      let emittedOrdinal = 0;
      const words = restored?.effectiveParagraphs ?? sectionParagraphs(view.review.draft.paragraphs, reference).map(p => p.text);
      for (const value of words) {
        const wording = text('p', value); wording.className = 'profile-text'; item.append(wording);
        emittedOrdinal++; wording.dataset.cvParagraph = `${fact.id}-${fact.revision}-${emittedOrdinal}`;
        if (service.wording && opener) {
          const target = { factId: fact.id, factRevision: fact.revision, emittedOrdinal };
          const name = editName(emittedOrdinal, opener.cue);
          const edit = markCvWordingOpener(button(name, wordingFocus(target), () => openWording(target), wordingHeld));
          if (wordingResult && edit.dataset.cvFocus === wordingFocus(wordingResult.target)) {
            const group = doc.createElement('div'); group.className = 'campaign-cv-wording-result';
            status.className = 'feedback feedback-success'; status.id = 'campaign-cv-saved-wording';
            edit.setAttribute('aria-details', status.id);
            if (priorOrders.length) edit.setAttribute('aria-describedby', comparisonId);
            group.append(edit, status);
            item.append(group);
          } else item.append(edit);
        }
      }
      item.append(text('small', `Confirmed source · ${fact.source} · Revision ${fact.revision}`, `source-${fact.id}-${fact.revision}`));
      const controls = doc.createElement('div'); controls.className = 'campaign-cv-actions';
      controls.dataset.cvText = `actions-${fact.id}-${fact.revision}`;
      controls.append(
        button('Move up', `up-${fact.id}`, () => move(reference, -1), () => editsHeld() || !canMove(index, -1), `Move up ${label}`),
        button('Move down', `down-${fact.id}`, () => move(reference, 1), () => editsHeld() || !canMove(index, 1), `Move down ${label}`),
      );
      membershipAction(controls, button('Omit from this CV', `omit-${fact.id}`, () => omitSection(reference),
        () => editsHeld() || membershipHeld() || !!omission || !!restoration,
        `Omit from this CV · ${actionCue(reference)} · Position ${index + 1} of ${order.length}`));
      item.append(controls); groups.append(item);
    });
    orderFlow.append(groups); section.append(orderFlow);
    let dragHelp: HTMLElement | undefined;
    function enableDrag() {
      if (dragHelp || order.length <= 1 || editsHeld() || reviewingFile) return;
      dragHelp = text('p', 'Drag a grip to reorder sections, or use Move up and Move down.', 'drag-instruction');
      groups.before(dragHelp);
      const notice = text('p', '');
      notice.className = 'feedback';
      const reference = ({ id, revision }: FactReference) => ({ id, revision });
      drag = attachSectionDrag(groups, {
        order, restored: restoration,
        labelFor(reference) {
          const fact = labels.find(item => sameSection(item, reference));
          if (fact && labels.every(item => item === fact || item.source !== fact.source)) {
            return fact.source;
          }
          return labelFor(reference);
        },
        available: () => !disposed && !editsHeld() && !reviewingFile && mountedSection === section && host.contains(section),
        identity: () => ({
          binding: view.binding, root: view.root, head: view.head, operation: view.review.operation,
          content: view.review.contentDigest, state: view.review.state,
          eligibility: view.review.draft.eligibility, members: view.review.draft.sectionMembership?.included,
          sources: view.review.draft.facts.map(reference),
          requested: view.review.draft.request.facts.map(reference),
          // A restored block still lives only in the original review until Save.
          restoring: restoration && { source: view.membershipRoot?.operation,
            content: view.membershipRoot?.contentDigest, block: savedBlock(restoration),
            sources: view.membershipRoot?.draft.facts.map(reference),
            requested: view.membershipRoot?.draft.request.facts.map(reference) },
          order, restoration, omission,
        }),
        settle(reference, index, release) {
          const from = order.findIndex(ref => sameSection(ref, reference)), name = labelFor(reference);
          if (index === null || index === from) {
            const outcome = index === null ? `${name} Move canceled.` : `${name} stayed at position ${index + 1} of ${order.length}.`;
            const scroll = captureDocumentScroll(doc);
            // Do not replace the list, a selected passage or its reading position.
            if (!notice.isConnected) section.append(notice);
            notice.textContent = outcome;
            scroll.restore();
            feedback.begin(release)(section, index === null ? { outcome: 'canceled' }
              : { outcome: 'unchanged', position: index + 1, count: order.length }, outcome);
            return;
          }
          const next = withoutSection(order, reference);
          next.splice(index, 0, reference);
          // Use the actual focus at release. A changed drop can remove
          // a file decision or a previously available movement direction.
          const key = focused(), owner = doc.activeElement;
          // A split selection may collapse during redraw, but still owns the viewport.
          const selectedAtRelease = doc.getSelection()?.isCollapsed === false;
          const wasEnabled = owner instanceof HTMLButtonElement && !owner.disabled && owner.getAttribute('aria-disabled') !== 'true';
          const before = order;
          if (!applyMove(reference, next)) return;
          const edge = wasEnabled && order.find((item, i) => (key === 'up-' + item.id && !canMove(i, -1)) ||
            (key === 'down-' + item.id && !canMove(i, 1)));
          const destination = key === 'present-file' || key === 'save-file' ? reference : edge;
          reportMove(before, reference, 'moved', () => {
            const heading = destination ? 'section-' + destination.id : undefined;
            const reveal = !selectedAtRelease && doc.activeElement === owner;
            const control = render(heading ?? key, key, false, 'drop');
            mountedSection?.querySelector('.campaign-cv-sections')?.children[index]?.classList.add('campaign-cv-placed');
            if (heading && reveal && control?.dataset.cvFocus === heading) revealDroppedHeading(control);
          }, release);
        },
      });
    }
    const cue = submission ?? savedOrderCue();
    const orderCueElement = cue && text('p', cue.state === 'saving' ? 'Saving order…' : `Saved revision ${cue.revision.ordinal}.`,
      'order-cue-' + cue.request.requestId);
    if (orderCueElement && cue) {
      orderCueElement.className = 'campaign-cv-order-cue';
      orderCueElement.dataset.state = cue.state;
      orderFlow.append(orderCueElement);
    }
    const actions = doc.createElement('div'); actions.className = 'campaign-cv-actions';
    if (!omission && !restoration) actions.classList.add('campaign-cv-order-actions');
    const previousMove = moves.at(-1);
    actions.append(button('Undo move', 'undo', undo, () => editsHeld() || !previousMove || !sameGroups(previousMove.order, order)));
    if (omission) {
      const intent: OrderIntent = { kind: 'omit_section', target: omission.target };
      const permitted = sameOrder(omission.orderAtOmission, view.head.order) && draftAllows(intent, view.head, order);
      if (!pending) {
        actions.append(text('p', `Unsaved omission · ${sourceCue(omission.target)}`));
        if (!order.length && !view.review.draft.request.narrative) {
          actions.append(text('p', 'Restore a section or choose a narrative before saving this CV.'));
        } else if (!permitted) {
          actions.append(text('p', 'Undo the omission and save your changed order first, then omit this section.'));
        }
        membershipAction(actions, button('Save omission', 'save-omission', () => void start(order, view.head, intent, 'save-omission'),
          () => editsHeld() || membershipHeld() || !permitted || previewOmissionUndo));
      }
    } else if (restoration) {
      const target = restoration;
      const index = order.findIndex(ref => sameSection(ref, target));
      const intent: OrderIntent = { kind: 'restore_section', target };
      if (!pending) {
        actions.append(text('p', `Unsaved restoration · ${sourceCue(target)} · ${placement(order, index)}.`));
        membershipAction(actions, button('Save restoration', 'save-restoration', () => void start(order, view.head, intent, 'save-restoration'),
          () => editsHeld() || membershipHeld() || !draftAllows(intent, view.head, order)));
        actions.append(button('Undo restoration', 'undo-restoration', undoRestoration, editsHeld, `Undo restoration · ${actionCue(target)}`));
      }
    } else {
      const save = button('Save order', 'order-save', trigger => void start(order, view.head, { kind: 'reorder' }, 'order-save', trigger),
        () => editsHeld() || !dirty());
      saveControlIdentity.set(save, structuredClone({ binding: view.binding, parent: view.head.operation, order, generation }));
      actions.append(save);
    }
    if (view.previous && sameGroups(view.previous.order, view.head.order) && !confirming) actions.append(button('Restore previous order', 'restore', () => {
      ordinaryOrderCue = undefined;
      confirming = true; render('confirm-restore');
    }, () => editsHeld() || dirty()));
    if (view.previous && confirming) {
      const previous = view.previous;
      actions.append(text('p', `Save the order from revision ${previous.ordinal} as a new revision.`),
        button('Confirm restore', 'confirm-restore', () => {
          confirming = false; void start(previous.order, view.head, { kind: 'restore', revision: previous.operation }, 'confirm-restore');
        }, recovery.holdsEdits()), button('Cancel restore', 'cancel-restore', () => { confirming = false; render('restore'); }));
    }
    if (service.wording) {
      const check = button('Check saved CV wording', 'wording-check', () => openWording(), wordingHeld);
      if (priorOrders.length) check.setAttribute('aria-describedby', comparisonId);
      check.classList.add('campaign-cv-wording-action');
      const label = doc.createElement('span');
      label.className = 'campaign-cv-wording-label';
      label.append(...check.childNodes);
      check.append(label);
      actions.append(check);
    }
    orderFlow.append(actions);

    if (priorOrders.length) {
      const comparison = doc.createElement('section');
      comparison.className = 'feedback'; comparison.dataset.cvOrderComparison = '';
      const next = view.head.order.length > 1
        ? 'Use Move up and Move down in Fact sections to change the current order.'
        : 'Use Restore section to bring back an omitted section before moving it.';
      const explanation = text('p', 'The included sections changed. Compare your unsaved order with the saved order. ' + next,
        'order-comparison-message');
      explanation.id = comparisonId;
      comparison.append(explanation, heading('h2', 'Current saved order', undefined, 'comparison-saved'),
        summary(view.head.order, 'comparison-current'));
      priorOrders.forEach((prior, index) => {
        const label = priorOrders.length === 1 ? 'Your unsaved order' : `Your unsaved order ${index + 1}`;
        comparison.append(heading('h2', label, undefined, 'comparison-local-' + index), summary(prior, 'comparison-prior-' + index));
      });
      const dismiss = button('Dismiss comparison', 'dismiss-order-comparison', () => {
        priorOrders = []; say('Order comparison dismissed.');
        render(order.length ? 'section-' + order[0].id : 'omitted-sections', 'dismiss-order-comparison');
      }, () => busy || checkingRestoreSources || !!pending);
      dismiss.setAttribute('aria-describedby', explanation.id);
      comparison.append(dismiss);
      section.append(comparison);
    }

    const savedOmissions = (savedMembership?.omitted ?? []).filter(block => !restoration || !sameSection(block.source, restoration));
    const localTarget = omission?.target ?? (pending?.request.intent.kind === 'omit_section' ? pending.request.intent.target : undefined);
    if (localTarget || savedOmissions.length) {
      const omitted = doc.createElement('section');
      omitted.dataset.cvText = 'omitted-list';
      omitted.append(heading('h2', 'Omitted sections', 'omitted-sections'));
      const blocks = savedOmissions.map(block => ({ target: block.source, words: block.effectiveParagraphs, local: false }));
      if (localTarget && !blocks.some(block => sameSection(block.target, localTarget))) {
        blocks.push({ target: localTarget, words: sectionParagraphs(view.review.draft.paragraphs, localTarget).map(p => p.text), local: true });
      }
      for (const block of blocks) {
        const name = actionCue(block.target);
        const fact = labels.find(item => sameSection(item, block.target));
        omitted.append(heading('h3', labelFor(block.target), undefined, `heading-${block.target.id}-${block.target.revision}`));
        block.words.forEach((words, index) => {
          const paragraph = text('p', words); paragraph.className = 'profile-text';
          paragraph.dataset.cvParagraph = `${block.target.id}-${block.target.revision}-${index + 1}`;
          omitted.append(paragraph);
        });
        if (fact) omitted.append(text('small', `Confirmed source · ${fact.source} · Revision ${fact.revision}`,
          `source-${fact.id}-${fact.revision}`));
        if (block.local && omission && !pending) {
          if (previewOmissionUndo) {
            const position = restoredPosition(order, omission);
            const left = order[position - 1], right = order[position];
            const neighbors = [left && `after ${sourceCue(left)}`, right && `before ${sourceCue(right)}`].filter(Boolean).join(' and ');
            const choices = doc.createElement('div');
            choices.className = 'campaign-cv-actions campaign-cv-placement-actions';
            choices.append(
              button('Confirm undo omission', 'confirm-undo-omission', applyOmissionUndo, editsHeld),
              button('Keep omission', 'keep-omission', () => { previewOmissionUndo = false; render('undo-omission', 'keep-omission'); }, editsHeld));
            omitted.append(text('p', `Put ${name} at position ${position + 1} of ${order.length + 1}${neighbors ? `, ${neighbors}` : ''}.`), choices);
          } else omitted.append(button('Undo omission', 'undo-omission', undoOmission, editsHeld, `Undo omission · ${name}`));
        } else if (!block.local) {
          const proposed = suggestedOrder(block.target);
          const index = proposed.findIndex(ref => sameSection(ref, block.target));
          const position = placement(proposed, index);
          omitted.append(text('p', `Suggested placement · ${position}.`, `placement-${block.target.id}-${block.target.revision}`));
          const restore = button('Restore section', `restore-section-${block.target.id}`, () => restoreSection(block.target),
            () => editsHeld() || membershipHeld() || dirty() || !view.membershipRoot || !options.verifyRestoreSources,
            `Restore section · ${name} · position ${index + 1} of ${proposed.length}`);
          controlIdentity.set(restore, block.target);
          membershipAction(omitted, restore);
          if (dirty() && !pending && !omission && !restoration) omitted.append(text('p', 'Undo your unsaved moves to restore a section into the saved order.'));
        }
      }
      section.append(omitted);
    }

    const changed = conflict();
    const recoveryLabel = ({ intent, requestId }: OrderRequest) => {
      const name = changesMembership(intent)
        ? (intent.kind === 'omit_section' ? 'Omission' : 'Restoration') + ' · ' + sourceCue(intent.target)
        : intent.kind === 'restore' ? 'Previous order' : intent.kind === 'use_details' ? 'Contact details' : 'Section order';
      return name + ' · Save ' + requestId;
    };
    const saveActions = doc.createElement('div'); saveActions.className = 'campaign-cv-actions';
    function appendCheck(group: HTMLElement, request: OrderRequest, action: () => void) {
      const check = button('Check this save', 'order-check', action, () => busy || checkingRestoreSources,
        'Check this save · ' + recoveryLabel(request));
      controlIdentity.set(check, request);
      // An unreadable recheck has no advisory head. Its owner is still
      // the original order, never a sibling shown beside it.
      const rechecking = pending?.request.requestId === request.requestId && pending.recheckingChoice;
      if (checkFeedback && !status.hidden && (changesMembership(request.intent) || recovery.holdsEdits() ||
          (request.intent.kind === 'reorder' && (rechecking || conflict() || recovery.reapplied.has(request.requestId))) ||
          orderDecisionDestination === 'order-check')) {
        // Move the existing status beside its owner. A second live node
        // would duplicate the result and could refer to a different save.
        status.id = 'campaign-cv-section-save-status';
        const focusedOrder = request.intent.kind === 'reorder' && focus === 'order-check';
        if (focusedOrder && onlyFrom === 'keep-saved' && orderDecisionDestination === 'order-check' &&
            !recoveryFocus && !doc.hidden && !host.closest('[hidden], [inert]')) {
          feedback.nameFailedCheck(check, status);
        } else feedback.describeCheck(check, status, focusedOrder && (orderMessage || recoveryFocus === 'preserve'));
        group.append(status);
      }
      group.append(check);
    }
    if (pending) {
      if (changed) {
        const panel = doc.createElement('section');
        if (changesMembership(pending.request.intent)) panel.dataset.cvSectionComparison = '';
        const caption = orderComparison && pending.observedHead && !sameValue(pending.observedHead, changed)
          ? 'Last compared order' : 'Current saved order';
        panel.append(heading('h2', caption, 'comparison'), summary(changed.order, 'winning-order'),
          heading('h2', 'Your unsaved order', undefined, 'unsaved-order'), summary(pending.request.order, 'proposed-order'));
        if (orderComparison) {
          panel.append(heading('h3', 'Revision ' + changed.ordinal, undefined, 'winning-revision'));
          const proposed = pending.request.order;
          for (const [label, refs, others] of [['Omitted', proposed, changed.order], ['Restored', changed.order, proposed]] as const) {
            for (const ref of refs) if (!others.some(other => sameSection(other, ref))) {
              panel.append(text('p', label + ' · ' + sourceCue(ref), 'order-change-' + ref.id));
            }
          }
          if (!sameGroups(proposed, changed.order)) {
            panel.append(text('p', 'The included sections changed. Your earlier order cannot be reapplied.', 'different-sections'));
          }
          if (orderComparison.ready) panel.append(text('p',
            'Keep saved CV changes no saved content. Your earlier order stays pending in CV saves.', 'keep-order-hint'));
        }
        if (sectionComparison) {
          const { blocks, head, target, satisfied, proposal } = sectionComparison;
          const restoring = pending.request.intent.kind === 'restore_section';
          panel.append(heading('h3', 'Revision ' + head.ordinal + ' · ' + (restoring ? 'Restoration' : 'Omission') +
            ' · ' + sourceCue(target), undefined, 'section-change'));
          for (const { source, before, saved } of blocks) {
            if (!sameSection(source, target)) panel.append(heading('h3', sourceCue(source), undefined, 'comparison-' + source.id));
            for (const [phase, block] of [['Earlier', before], ['Current', saved]] as const) {
              const key = 'comparison-' + phase + '-' + source.id + '-' + source.revision;
              panel.append(text('p', phase + ' wording · ' + (block.included ? 'Included' : 'Omitted'), key));
              block.words.forEach((value, i) => {
                const paragraph = text('p', value, key + '-' + i); paragraph.className = 'profile-text';
                panel.append(paragraph);
              });
            }
          }
          if (satisfied) panel.append(text('p', 'Another save has already ' + (restoring ? 'included' : 'omitted') +
            ' this section. That is a different save.', 'already-changed'));
          else if (proposal && restoring) {
            const position = proposal.findIndex(source => sameSection(source, target));
            panel.append(text('p', 'Suggested return · ' + placement(proposal, position) + '.', 'suggestion'));
          } else if (!proposal) panel.append(text('p', 'At least one section or narrative must remain in this CV.'));
        }
        section.append(panel);
      }
      const recovery = doc.createElement('div'); recovery.className = 'campaign-cv-actions';
      const identity = recoveryLabel(pending.request);
      if (changesMembership(pending.request.intent) || orderComparison) recovery.append(text('p', identity, 'active-section-save'));
      appendCheck(recovery, pending.request, () => void checkPending());
      if (orderComparison?.ready && changed) {
        recovery.append(button('Keep saved CV', 'keep-saved', () => void keepSavedOrder(), busy,
          'Keep saved CV · Revision ' + changed.ordinal + ' · ' + identity));
      }
      if (sectionComparison?.ready && changed) {
        recovery.append(button('Keep saved CV', 'keep-saved', () => void reviewWinner(false), busy));
        if (mayPrepare()) {
          const action = pending.request.intent.kind === 'restore_section' ? 'restoration' : 'omission';
          recovery.append(button('Review ' + action, 'review-' + action, () => void reviewWinner(true), busy));
        } else if (sectionComparison.proposal) {
          const help = nextSave ? 'Use Review CV saves and More CV saves to check the remaining pages.'
            : readingOverLocalMoves ? 'Your local moves are separate. Keep the saved CV to return to them.'
            : 'Check the other unconfirmed save before reviewing another change.';
          recovery.append(text('p', help, 'section-review-held'));
        }
      } else if (checkingFromContinue) {
        recovery.append(button('Continue this save', 'continue', () => {}, true));
      } else if (advisory?.head && advisory.evidence === 'current' && maySubmit(pending)) {
        if (changed && !changesMembership(pending.request.intent)) recovery.append(button('Reapply to current revision', 'reapply',
          () => void start(pending!.request.order, changed, reapplyIntent(pending!.request), 'reapply'),
          busy || !draftAllows(reapplyIntent(pending.request), changed, pending.request.order)));
        else if (!changed) recovery.append(button('Continue this save', 'continue', () => void continueSave(), busy));
      }
      section.append(recovery);
    } else if (checkedReceipt) {
      const receipt = checkedReceipt, label = recoveryLabel(receipt.request);
      if (recovery.pending.size) saveActions.append(text('p', saveStatus(receipt) + ' · ' + label, 'selected-receipt'));
      appendCheck(saveActions, receipt.request, () => void checkTerminal(receipt));
    }

    for (const [id, operation] of recovery.pending) {
      if (id === pending?.request.requestId) continue;
      const group = doc.createElement('div'), label = recoveryLabel(operation.request);
      group.className = 'campaign-cv-actions';
      const check = button('Check this save', 'recover-save-' + id, () => recover(operation),
        () => busy || checkingRestoreSources || (confirming && !recovery.holdsEdits()), 'Check this save · ' + label);
      controlIdentity.set(check, operation.request);
      group.append(text('p', 'Unconfirmed · ' + label, 'unconfirmed-' + id), check);
      section.append(group);
    }

    if (retainedSaves.length || nextSave) {
      const saved = doc.createElement('section');
      saved.id = 'campaign-cv-retained-saves';
      const open = button(savesOpen ? 'Hide CV saves' : 'Review CV saves', 'show-saves', () => {
        savesOpen = !savesOpen;
        if (filePending && !savedMembership) {
          saved.hidden = !savesOpen;
          open.textContent = savesOpen ? 'Hide CV saves' : 'Review CV saves';
          open.setAttribute('aria-expanded', String(savesOpen));
        } else render();
      });
      open.setAttribute('aria-expanded', String(savesOpen));
      open.setAttribute('aria-controls', saved.id);
      saved.hidden = !savesOpen;
      saved.append(heading('h2', 'CV saves', 'saves-heading'));
      if (pageMessage) {
        const status = text('p', pageMessage);
        if (!options.announce) status.setAttribute('role', 'status');
        saved.append(status);
      }
      const list = doc.createElement('ol');
      for (const save of retainedSaves) {
        const row = doc.createElement('li');
        const id = save.request.requestId;
        const caption = changesMembership(save.request.intent)
          ? (save.outcome.state === 'pending' && !recovery.kept(save, view) ? 'Pending' : saveStatus(save)) + ' · ' + recoveryLabel(save.request)
          : `${saveStatus(save)} · ${id.slice(-8)}`;
        const select = button('Select this save', `select-${id}`, () => selectSave(save), selectingHeld,
          'Select this save · ' + caption);
        controlIdentity.set(select, save.request);
        const selected = id === selectedSave();
        select.setAttribute('aria-pressed', String(selected));
        row.append(text('p', caption), summary(save.request.order), select);
        list.append(row);
      }
      saved.append(list);
      if (nextSave) saved.append(button('More CV saves', 'more-saves', () => void readMoreSaves(), () => readingSaves || busy));
      saveActions.append(open);
      section.append(saveActions, saved);
    } else if (saveActions.childElementCount) section.append(saveActions);

    const files = doc.createElement('section');
    let updateComparison: (() => void) | undefined;
    files.className = 'campaign-cv-file';
    const fileHeading = heading('h2', 'CV file', undefined, 'cv-file');
    fileHeading.id = 'campaign-cv-file-heading-' + binding.draftId;
    files.setAttribute('aria-labelledby', fileHeading.id);
    files.append(fileHeading);
    const saveFileButton = () => button('Save this document', 'save-file', () => void saveFile(), editsHeld);
    function identifyReviewedRevision(submit: HTMLButtonElement) {
      const reviewed = text('p', `Reviewed revision ${view.head.ordinal}. File not yet saved.`, 'reviewed-revision');
      reviewed.id = 'campaign-cv-reviewed-revision';
      submit.id = 'campaign-cv-save-document';
      submit.setAttribute('aria-labelledby', submit.id + ' ' + reviewed.id);
      return reviewed;
    }
    const fileScope = savedMembership && `Revision ${view.head.ordinal} · ${savedMembership.included.length} included · ${savedMembership.omitted.length} omitted`;
    function appendSavedFile(document: SavedDocument) {
      const info = doc.createElement('div'), version = document.fileVersionId;
      info.append(text('p', document.filename, 'file-name-' + version), ' ',
        text('p', 'Saved file version ' + version, 'file-' + version), ' ',
        text('p', `${fileScope ?? 'Revision ' + view.head.ordinal} · ${document.byteLength} bytes`, 'file-revision-' + version));
      info.tabIndex = -1; info.dataset.cvFocus = 'file-saved';
      info.setAttribute('role', 'group');
      files.append(info);
      if (recordedFileOnly) {
        files.append(text('p', unconfirmedFileDescription));
      } else if (confirmedFile && options.receipts) {
        const receipt = confirmedFile;
        const entry = { ...view.review, state: 'saved' as const, document: receipt.document };
        const selection = !refreshRequired && options.receipts.select(entry, { receipt, view });
        if (selection) {
          const control = savedCvReceiptControl(doc, selection, () => !disposed && !wordingEditor &&
            mountedSection === section && section.parentElement === host && confirmedFile === receipt);
          control.panel.setAttribute('role', 'group');
          control.panel.setAttribute('aria-label', `Saved Word file · ${receipt.document.filename} · Version ${receipt.document.fileVersionId}`);
          control.action.dataset.cvFocus = 'inspect-file';
          receiptActions.set(control.action, receipt);
          files.append(control.panel);
        } else {
          files.append(text('p', unconfirmedFileDescription));
        }
      } else if (options.receipts) {
        files.append(text('p', 'To check this file, open Document review history.'));
      }
      // A focused paragraph can stop speaking at its first visual line. The
      // complete visible text names this one group, including any recovery.
      const hint = info.nextElementSibling;
      info.setAttribute('aria-label', info.textContent + (hint?.tagName === 'P' ? ' ' + hint.textContent : ''));
      return info;
    }
    let fileCheck: HTMLButtonElement | undefined, fileStatus: HTMLElement | undefined;
    function appendFileRecovery(progress: HTMLElement) {
      const check = button('Check this file save', 'file-check', () => void checkFile(), () => busy);
      fileCheck = check;
      fileStatus = progress;
      files.append(documentRecoveryFeedback(progress, check, 'campaign-cv-file-recovery-status'));
      return check;
    }
    if (savedFile) appendSavedFile(savedFile);
    if (filePending) {
      if (fileScope) files.append(text('p', fileScope, 'file-scope'));
      appendFileRecovery(separateFileStatus ? text('p', fileFeedback) : status);
    } else if (!savedFile && (retainedFilePending || !dirty())) {
      if (!fileReview && !retainedFilePending) {
        if (reviewMessageAtAction) files.append(status);
        files.append(button('Review CV file', 'present-file', () => void presentFile(), editsHeld));
      } else if (!retainedFilePending && fileReview?.state === 'reviewed') {
        const submit = saveFileButton();
        if (fileScope) {
          const preview = doc.createElement('div');
          preview.dataset.cvFilePreview = '';
          documentLines(fileReview.draft).forEach(({ text: words, provenance }, index) => {
            const line = text('p', words, `file-line-${index}`); line.className = 'profile-text'; preview.append(line);
            if (provenance.kind === 'contact_details') line.dir = 'auto';
          });
          const scope = text('p', fileScope, 'file-scope');
          scope.id = 'campaign-cv-file-scope';
          submit.setAttribute('aria-describedby', scope.id);
          files.append(heading('h3', 'Reviewed DOCX', 'file-review'), preview, scope);
        } else {
          files.append(identifyReviewedRevision(submit));
        }
        files.append(submit);
      }
      if (!savedMembership && (reviewingFile || retainedFilePending || fileReview?.state === 'save_pending')) {
        const result = doc.createElement('div');
        const title = heading('h3', 'CV file save unconfirmed', 'file-held');
        const explanation = text('p', pendingFileMessage);
        explanation.id = 'campaign-cv-pending-file-review';
        title.setAttribute('aria-describedby', explanation.id);
        result.append(title, explanation);
        const appendRetainedCheck = () => {
          if (!retainedFilePending) return;
          const description = text('p', `Revision ${view.head.ordinal}. ${retainedFileFeedback}`, 'retained-file-status');
          const check = button('Check this file save', 'file-check', () => void checkFile(),
            busy || checkingRestoreSources || confirming || refreshRequired || !currentHead(view.head));
          result.append(documentRecoveryFeedback(description, check, 'campaign-cv-file-recovery-status'));
        };
        appendRetainedCheck();
        result.hidden = reviewingFile;
        files.append(result);
        const review = files.querySelector<HTMLButtonElement>('[data-cv-focus="present-file"]');
        if (reviewingFile && review) showFileReviewInPlace = ownsFocus => {
          const reviewed = fileReview?.state === 'reviewed';
          let decision: { submit: HTMLButtonElement; note: HTMLElement } | undefined;
          // Restoring grips and later releasing the old action can each push
          // a different reader out of view. Measure only around that change.
          const keepCurrent = () => {
            const active = doc.activeElement;
            if (!reviewed || doc.hidden || !doc.getSelection()?.isCollapsed || !(active instanceof HTMLElement) ||
                !active.dataset.cvFocus || !section.contains(active) || active.closest('[hidden], [inert]')) return;
            const keep = visibleMaterialFocus(active);
            if (!keep) return;
            // Removing the occupied Review can clip just the first line of
            // the reason above Save. Respect a reason already scrolled away.
            const note = decision?.submit === active ? decision.note : undefined;
            const before = note?.getBoundingClientRect();
            return () => {
              keep(active);
              if (!note || !before?.height || before.top < 0 || note.nextElementSibling !== active ||
                !active.isConnected || doc.activeElement !== active || !doc.hasFocus() || doc.hidden ||
                !doc.getSelection()?.isCollapsed) return;
              const top = note.getBoundingClientRect().top;
              if (top >= 0) return;
              // Restore the old reading position up to the space left by
              // the lower edge of the six-pixel focus indicator.
              const limit = (doc.defaultView?.innerHeight ?? 0) - 6 - (active.getBoundingClientRect().bottom - top);
              if (limit >= 0) (doc.scrollingElement ?? doc.documentElement).scrollTop += top - Math.min(before.top, limit);
            };
          };
          const keep = keepCurrent();
          // Restore the controls in place so the current focus and selected text stay connected.
          for (const control of controlsHeldForReview) {
            if (control !== review) control.removeAttribute('aria-disabled');
          }
          updateComparison?.();
          if (reviewed) {
            // A late success is available for deliberate navigation. Rebuilding
            // this section would refocus the reader and speak over their action.
            review.tabIndex = -1;
            const submit = saveFileButton();
            decision = { submit, note: identifyReviewedRevision(submit) };
            // Save stays next after Review, ahead of the layout comparison.
            result.replaceWith(decision.note, submit);
            enableDrag();
          } else {
            appendRetainedCheck();
            result.hidden = false;
          }
          const selected = doc.getSelection();
          const includes = (node: Node) => !!selected && !selected.isCollapsed && selected.rangeCount > 0 &&
            selected.getRangeAt(0).intersectsNode(node);
          if (ownsFocus && selected?.isCollapsed !== false) title.focus({ preventScroll: true });
          const cleanup = new AbortController();
          const reading = observeReviewText(section);
          cleanup.signal.addEventListener('abort', reading.dispose, { once: true });
          const removeUnused = () => {
            if (!includes(status)) status.hidden = true;
            if (review.isConnected && doc.activeElement !== review && !includes(review)) review.remove();
            if (status.hidden && !review.isConnected) cleanup.abort();
          };
          let arriving: HTMLElement | null = null;
          const retireReleasedNodes = () => {
            if (cleanup.signal.aborted || reading.deferWhilePressed(retireReleasedNodes)) return;
            // WebKit can drain microtasks with the body active between blur
            // and focusin. Measure the actual destination before removing Review.
            if (arriving?.isConnected && section.contains(arriving) && doc.activeElement === doc.body &&
              doc.hasFocus() && !doc.hidden) return;
            arriving = null;
            const preserve = keepCurrent();
            removeUnused();
            preserve?.();
          };
          removeUnused();
          keep?.();
          if (ownsFocus) revealSavedCvControl(title, explanation);
          if (!cleanup.signal.aborted) {
            pendingReviewCleanup = cleanup;
            const options = { signal: cleanup.signal };
            doc.addEventListener('selectionchange', retireReleasedNodes, options);
            doc.addEventListener('focusin', retireReleasedNodes, options);
            // A blur to browser chrome or the document body may have no following focusin.
            review.addEventListener('blur', event => {
              arriving = reviewed && event.relatedTarget instanceof HTMLElement ? event.relatedTarget : null;
              queueMicrotask(retireReleasedNodes);
            }, options);
          }
        };
      }
    }
    if (service.previewLayout) {
      const compare = button('Compare CV layouts', 'compare-layouts', opener =>
        compareLayouts(opener, () => updateComparison?.()));
      const help = text('p', '', 'layout-comparison-step');
      help.id = 'cv-layout-comparison-step';
      help.className = 'hint';
      updateComparison = () => {
        const hold = comparisonHold();
        help.hidden = !hold;
        help.textContent = hold;
        if (hold) {
          compare.setAttribute('aria-disabled', 'true');
          compare.setAttribute('aria-describedby', help.id);
        } else {
          compare.removeAttribute('aria-disabled');
          compare.removeAttribute('aria-describedby');
        }
      };
      updateComparison();
      files.append(help, compare);
    }
    section.append(files);
    function identifyFileControls() {
      for (const control of files.querySelectorAll<HTMLElement>('[data-cv-focus]')) controlIdentity.set(control, exportReference());
    }
    identifyFileControls();
    if (!savedMembership) {
      const reviewed = exportReference();
      updatePlainFile = (input, state, from, reveal) => {
        if (disposed || wordingEditor || mountedSection !== section || section.parentElement !== host ||
            files.parentElement !== section || fileHeading.parentElement !== files || !exactExport(reviewed, input) ||
            !exactExport(input, exportReference())) return false;
        const active = doc.activeElement;
        const ownsFocus = doc.hasFocus() && active instanceof HTMLElement && files.contains(active) && active.dataset.cvFocus === from;
        const scroll = captureDocumentScroll(doc);
        const selection = doc.getSelection();
        const restoreSelection = selection?.isCollapsed === false ? retainDraftSelection() : undefined;
        const keepReader = !ownsFocus && !doc.hidden && selection?.isCollapsed &&
          active instanceof HTMLElement && section.contains(active) ? visibleMaterialFocus(active) : undefined;
        let destination: HTMLElement | undefined;
        let retired: Element[] = [];
        // The layout comparison stays last, below whatever the file action adds.
        const layoutStep = files.querySelector(':scope > [data-cv-text="layout-comparison-step"]');
        const layoutAction = files.querySelector(':scope > [data-cv-focus="compare-layouts"]');
        const end = files.lastElementChild;
        if (state === 'saved' && savedFile) {
          if (fileStatus && files.contains(fileStatus)) fileStatus.textContent = savedFileMessage;
          else files.append(text('p', savedFileMessage));
          if (fileCheck && files.contains(fileCheck)) retired = [fileCheck];
          destination = appendSavedFile(savedFile);
          enableDrag();
        } else if (fileCheck && fileStatus) {
          fileStatus.textContent = fileFeedback;
          destination = fileCheck;
        } else {
          // Only the file action changes. Its heading and all draft text remain mounted.
          retired = [...files.children].filter(child => ![fileHeading, layoutStep, layoutAction].includes(child));
          const progress = text('p', fileFeedback);
          if (!options.announce) progress.setAttribute('role', 'status');
          destination = appendFileRecovery(progress);
          // Cancel an active gesture while preserving the heading and grip geometry.
          drag?.cancel();
        }
        while (layoutStep && end?.nextSibling) layoutStep.before(end.nextSibling);
        if (ownsFocus && destination && doc.hasFocus() && doc.activeElement === active && destination !== active) {
          destination.focus({ preventScroll: true });
        }
        retired.forEach(node => node.remove());
        groups.toggleAttribute('data-cv-drag-held', editsHeld());
        if (selection?.isCollapsed) restoreSelection?.(section);
        identifyFileControls();
        // Refresh the existing controls against the same gates used by a full render.
        for (const control of section.querySelectorAll<HTMLButtonElement>('button[data-cv-focus]')) {
          const action = actionsFor.get(control);
          if (!action) continue;
          if (action.disabled()) control.setAttribute('aria-disabled', 'true');
          else control.removeAttribute('aria-disabled');
        }
        updateComparison?.();
        if (ownsFocus && destination && reveal && doc.activeElement === destination && selection?.isCollapsed) {
          const other = state === 'saved' ? files.querySelector<HTMLElement>('[data-cv-focus="inspect-file"]') ?? destination.nextElementSibling
            : fileStatus;
          revealSavedCvControl(destination, other instanceof HTMLElement ? other : destination);
          return true;
        }
        scroll.restore();
        if (active instanceof HTMLElement) keepReader?.(active);
        return true;
      };
    }
    if (ordinarySaveEntry && foreground && doc.getSelection()?.isCollapsed && busy && pending &&
        generation === ordinarySaveEntry.generation + 1 && mountedSection === ordinarySaveEntry.section &&
        mountedSection.parentElement === host && host.isConnected &&
        mountedSection.querySelectorAll('button[data-cv-focus="order-save"]').length === 1 &&
        doc.activeElement === ordinarySaveEntry.trigger && mountedSection.contains(ordinarySaveEntry.trigger) &&
        !ordinarySaveEntry.trigger.closest('[hidden], [inert]') &&
        sameValue(pending.request, ordinarySaveEntry.request) && sameValue(view.head, ordinarySaveEntry.parent) &&
        sameValue(view.binding, ordinarySaveEntry.request.binding) && sameOrder(order, ordinarySaveEntry.request.order)) {
      const { trigger, request } = ordinarySaveEntry;
      const targets = section.querySelectorAll<HTMLButtonElement>('button[data-cv-focus="order-save"]');
      const next = targets.length === 1 ? targets[0] : undefined;
      const originalIdentity = saveControlIdentity.get(trigger), nextIdentity = next && saveControlIdentity.get(next);
      if (next && originalIdentity && nextIdentity &&
          sameValue(originalIdentity.binding, request.binding) && exactOperation(originalIdentity.parent, request.parent) &&
          originalIdentity.generation === ordinarySaveEntry.generation && nextIdentity.generation === generation &&
          sameOrder(originalIdentity.order, request.order) && sameValue(nextIdentity.binding, request.binding) &&
          exactOperation(nextIdentity.parent, request.parent) && sameOrder(nextIdentity.order, request.order) &&
          !trigger.hasAttribute('aria-disabled') &&
          actionsFor.get(next)?.disabled() === true && next.hasAttribute('aria-disabled') &&
          !next.closest('[hidden], [inert]') && keepOrderReader(mountedSection, section, trigger, next)) {
        section = mountedSection;
        groups = section.querySelector<HTMLOListElement>('.campaign-cv-sections')!;
        enableDrag();
        // Keep the already active native Save and its ancestor path. Its
        // controls and pending state are current; reveal without refocusing.
        if (doc.activeElement === trigger && doc.hasFocus() && doc.getSelection()?.isCollapsed) revealWorkspaceControl(trigger, orderCueElement);
        return trigger;
      }
    }
    if (orderSettlement || reflow && doc.getSelection()?.isCollapsed !== false) {
      const root = mountedSection;
      const reader = root?.isConnected && doc.activeElement instanceof HTMLElement && root.contains(doc.activeElement)
        && !doc.activeElement.closest('[hidden], [inert]') ? doc.activeElement : undefined;
      const request = reader && controlIdentity.get(reader);
      const exactCheck = reader && foreground && reflow?.waitingCheck && sameValue(request, reflow.waitingCheck);
      const retain = reader && foreground && reflow?.keepVisible && keepSectionReaderVisible(reader);
      const keep = reader && foreground && orderSettlement && fitLaterOrderReader && doc.getSelection()?.isCollapsed &&
        (ordinaryOrderPosition && reader.dataset.cvFocus === 'wording-check'
          ? wordingPosition?.apply ?? keepSectionReaderVisible(reader) : visibleMaterialFocus(reader));
      const key = exactCheck ? 'order-check' : reader?.dataset.cvFocus;
      let next = key && [...section.querySelectorAll<HTMLElement>('[data-cv-focus]')].find(
        control => control.dataset.cvFocus === key && sameValue(controlIdentity.get(control), request) &&
          !control.closest('[hidden], [inert]'));
      let finishedCheck: HTMLElement | undefined;
      if (orderSettlement && !next && reader?.dataset.cvFocus === 'order-check' && sameValue(request, orderSettlement)) {
        finishedCheck = doc.createElement('div'); finishedCheck.className = 'campaign-cv-actions';
        next = reader.cloneNode(true) as HTMLElement;
        next.setAttribute('aria-disabled', 'true'); next.tabIndex = -1;
        finishedCheck.append(next);
        (saveActions.parentElement === section ? saveActions : files).before(finishedCheck);
      }
      const checkDescription = orderSettlement && reader?.dataset.cvFocus === 'order-check' && next &&
        (next.getAttribute('aria-describedby') ?? next.getAttribute('aria-details'));
      if (orderSettlement && reader?.dataset.cvFocus === 'order-check' && next) {
        next.removeAttribute('aria-describedby'); next.removeAttribute('aria-details');
      }
      const steady = steadyOrder && reader?.dataset.cvFocus === 'wording-check' && next && wordingPosition?.prepareSteady(next);
      // Retire the verified order's progress after validating and reserving
      // its original reading position, before the final flow measurement.
      retireProgress?.();
      if (root && reader && next && keepOrderReader(root, section, reader, next)) {
        section = root;
        groups = section.querySelector<HTMLOListElement>('.campaign-cv-sections')!;
        if (finishedCheck && reader.parentElement) holdFinishedOrderCheck(reader, reader.parentElement);
        else if (checkDescription) reader.addEventListener('blur', () => {
          if (root.contains(reader) && root.contains(doc.getElementById(checkDescription))) reader.setAttribute('aria-describedby', checkDescription);
        }, { once: true });
        else if (reflow && key === 'order-check' && reader instanceof HTMLButtonElement && status.nextElementSibling === reader) {
          feedback.describeCheck(reader, status, true);
        }
        enableDrag();
        restoreSelection?.(section);
        if (steady && steady.fit()) return;
        scroll?.restore();
        if (exactCheck) revealWorkspaceControl(reader, status.nextElementSibling === reader ? status : null);
        else if (retain) retain();
        else if (keep) keep(reader);
        return;
      } else if (orderSettlement) {
        if (steady) steady.clear();
        finishedCheck?.remove();
        revealSectionSaveHint(section);
        host.replaceChildren(section);
        mountedSection = section;
        enableDrag();
        restoreSelection?.(section);
        scroll?.restore();
        return;
      }
    }
    enableDrag();
    revealSectionSaveHint(section);
    let control: HTMLElement | undefined;
    if (focus) {
      const targets = Array.from(section.querySelectorAll<HTMLElement>('[data-cv-focus]'));
      const byKey = (key: string) => targets.find(node => node.dataset.cvFocus === key);
      const retainedFallback = focus.startsWith('select-') && savesOpen
        ? byKey('more-saves') ?? byKey('saves-heading') ?? byKey('order-check') ?? byKey('result') : undefined;
      const checkFallback = focus === 'order-check' || focus === 'continue'
        ? byKey('order-check') ?? byKey('result') : undefined;
      control = byKey(focus) ?? retainedFallback ?? checkFallback;
    }
    feedback.restore(control, () => {
      host.replaceChildren(section);
      mountedSection = section;
      if (control && section.isConnected) {
        if (recoveryFocus) {
          control.focus({ preventScroll: true });
          if (recoveryFocus === 'reveal' && focus === 'file-check') {
            revealSavedCvControl(control, files.querySelector<HTMLElement>('#campaign-cv-file-recovery-status') ?? control);
          }
        } else if (returningToOrder && focus === 'heading') focusWorkspaceControl(control);
        else if (busy && onlyFrom === 'order-save' && target === onlyFrom && focus === target) {
          // Removing the grips can move Save below the window. Settle that
          // movement before the pending request starts watching for reading.
          focusWorkspaceControl(control, orderCueElement);
        } else if (focus === target && focus === 'result' && besideTitle) {
          focusWorkspaceControl(control, status);
        } else if (focus === 'order-check' && status.id === 'campaign-cv-section-save-status') {
          focusWorkspaceControl(control, status);
        } else if (focus === target && (onlyFrom === 'review-omission' || onlyFrom === 'review-restoration' || onlyFrom === 'keep-saved')) {
          focusWorkspaceControl(control, focus === 'save-omission' ? control.previousElementSibling as HTMLElement : null);
        } else if (onlyFrom === 'dismiss-order-comparison' && focus === target) {
          control.focus({ preventScroll: true });
          if (doc.activeElement === control) control.scrollIntoView?.({ block: 'center', inline: 'nearest', behavior: 'instant' });
        } else if ((reviewMessageAtAction && focus === 'present-file') ||
            (onlyFrom === 'present-file' && target === 'save-file' && focus === target)) {
          // Finish our scroll before the reader starts observing movement.
          // Restored order controls can then change where Save is painted.
          control.focus({ preventScroll: true });
          revealSavedCvControl(control, reviewMessageAtAction ? status : fileHeading);
        } else if ((onlyFrom === 'present-file' || onlyFrom === 'file-check') && target === 'refresh' && focus === target) {
          control.focus({ preventScroll: true });
          revealSavedCvControl(control, status);
        } else if (target === 'file-saved' && focus === target) {
          control.focus({ preventScroll: true });
          const next = files.querySelector<HTMLElement>('[data-cv-focus="inspect-file"]') ?? control.nextElementSibling;
          revealSavedCvControl(control, next instanceof HTMLElement ? next : control);
        } else if (target === 'file-review' && focus === target) {
          control.focus({ preventScroll: true });
          const fits = files.getBoundingClientRect().height + 24 <= (doc.defaultView?.innerHeight ?? 0);
          files.scrollIntoView?.({ block: fits ? 'nearest' : 'start', inline: 'nearest', behavior: 'instant' });
        } else control.focus();
        // A synchronous focus handler can send the user elsewhere. Keep that
        // destination without delivering the preceding action over it.
        if (doc.activeElement !== control) feedback.retire();
      }
      restoreSelection?.(section);
      scroll?.restore();
      if (control && control.dataset.cvFocus === old) retainReader?.(control);
    });
    return control;
  }

  function wordingFocus(target: ParagraphTarget) {
    return `edit-wording-${target.factId}-${target.factRevision}-${target.emittedOrdinal}`;
  }

  /** The last read of the saved draft was refused because only a newer version reads it. */
  let headNeedsLaterVersion = false;
  async function readHead(lastKnown: DraftView) {
    const result = await service.read(binding.scope.context, binding.draftId);
    headNeedsLaterVersion = !result.ok && isLaterVersion(result.reason);
    if (disposed || !result.ok || !result.value || !validDraftView(result.value, binding.scope.context, options.reviewIsValid, binding)
        || !exactOperation(result.value.root, lastKnown.root) || result.value.requests.saves.some(save => !matchesConfirmedSave(save))) return null;
    const current = result.value;
    if ((conflictingHistory && (!validDraftSaveHistory(current, current.requests.saves) || !recovery.consistent(current, current.requests))) ||
        current.head.ordinal < lastKnown.head.ordinal ||
        (current.head.ordinal === lastKnown.head.ordinal && (!sameValue(current.head, lastKnown.head)
          || current.review.contentDigest !== lastKnown.review.contentDigest || !sameValue(current.review.draft, lastKnown.review.draft))) ||
        (current.head.ordinal === lastKnown.head.ordinal + 1 && !exactOperation(current.head.parent, lastKnown.head.operation)) ||
        !acceptFileVersion(current.head, current.review.document)) return null;
    return current;
  }

  function adoptCurrent(current: DraftView, keepMoves = true) {
    const unchanged = sameOrder(current.head.order, view.head.order);
    // Never merge a proposal into a different set of sections. Keep the
    // original sequence for comparison, outside the editable order and Undo.
    if (keepMoves && (!pending || readingOverLocalMoves) && !omission && !restoration && dirty() &&
        !sameGroups(current.head.order, view.head.order) && !priorOrders.some(prior => sameOrder(prior, order))) {
      priorOrders.push(structuredClone(order));
    }
    // Opposite moves leave Undo available without creating an unsaved order.
    const preserveLocalOrder = keepMoves && !omission && !restoration &&
      (unchanged || dirty() && sameGroups(current.head.order, view.head.order));
    savedOrderChanged = preserveLocalOrder && (savedOrderChanged || !unchanged) && !sameOrder(order, current.head.order);
    observedHeads.set(view.head.ordinal, view.head);
    if (view.previous) observedHeads.set(view.previous.ordinal, view.previous);
    view = current;
    if (refusedProposal && !readingOverLocalMoves && exactOperation(refusedProposal.parent, view.head.operation) &&
        draftAllows(refusedProposal.intent, view.head, refusedProposal.order)) {
      order = [...refusedProposal.order];
      omission = localPendingOmission(refusedProposal);
      restoration = pendingRestoration(refusedProposal);
    } else if (!preserveLocalOrder) {
      order = [...view.head.order]; moves = []; omission = undefined; restoration = undefined; previewOmissionUndo = false;
    }
    refusedProposal = undefined;
    conflictingHistory = !validDraftSaveHistory(view, view.requests.saves) || !recovery.consistent(view, view.requests);
    retainedSaves = view.requests.saves.map(reconcileSave); nextSave = view.requests.nextBefore;
    if (!conflictingHistory) {
      recovery.recordHistory(view, view.requests);
      retainedSaves.forEach(save => recovery.observe(save, view));
    }
    retirePage(); readFileState();
  }

  function openWording(target?: ParagraphTarget) {
    if (!service.wording || editsHeld() || omission || restoration || !mountedSection) return;
    ordinaryOrderCue = undefined;
    retirePage();
    retireRetainedRead();
    drag?.dispose(); drag = undefined;
    // The person settles it there, so the next comparison reads it again.
    wordingWaiting = undefined;
    const editing = doc.createElement('div');
    editing.className = 'campaign-cv-wording-host';
    const original = mountedSection;
    const priorScroll = captureDocumentScroll(doc);
    // Keep the accepted draft, local order intent and original invoking row mounted.
    original.append(editing);
    const underlying = Array.from(original.children).filter(element => element !== editing
      && !(element instanceof HTMLElement && element.dataset.cvFocus === 'back')) as HTMLElement[];
    underlying.forEach(element => { element.inert = true; element.hidden = true; });
    function close(anchor?: ParagraphTarget, revealResult = false) {
      const ownedFocus = doc.hasFocus() && original.contains(doc.activeElement);
      releaseWordingLeave?.(); releaseWordingLeave = undefined;
      wordingEditor?.dispose(); wordingEditor = null;
      editing.remove();
      render();
      if (ownedFocus && host.isConnected) {
        const key = anchor ? wordingFocus(anchor) : 'wording-check';
        const control = Array.from(host.querySelectorAll<HTMLElement>('[data-cv-focus]'))
          .find(node => node.dataset.cvFocus === key) ?? host.querySelector<HTMLElement>('[data-cv-focus="result"]');
        priorScroll.restore();
        if (revealResult && control?.hasAttribute('aria-details')) focusWordingControl(control);
        else control?.focus();
      }
    }
    // A recheck can observe several revisions before the draft itself becomes visible again.
    let lastKnown = view;
    wordingEditor = mountCampaignCvWordingEditor(editing, {
      view, target, service: service.wording, makeId: options.makeId,
      announce: options.announce, appStatus: options.appStatus, appStatusPublication: options.appStatusPublication, correctSource: options.correctSource,
      close(anchor, checkedHead) {
        if (checkedHead !== undefined) {
          wordingResult = undefined;
          summaryMessage = undefined;
          message = '';
          if (checkedHead) adoptCurrent(checkedHead);
          else {
            if (lastKnown !== view) adoptCurrent(lastKnown);
            refreshRequired = true;
          }
        }
        close(anchor);
      },
      async readCurrent() {
        const current = await readHead(lastKnown);
        if (current) lastKnown = current;
        return current;
      },
      openSaved({ view: current, target, message }, alreadyAnnounced) {
        adoptCurrent(current);
        say(message, undefined, { target, alreadyAnnounced });
        close(target, true);
      },
    });
    releaseWordingLeave = options.workspace?.holdLeave(wordingEditor.departure);
  }

  function summary(references: FactReference[], identity?: string) {
    const list = doc.createElement('ol');
    if (identity) list.dataset.cvText = identity;
    for (const reference of references) {
      const item = doc.createElement('li'); item.textContent = labelFor(reference);
      if (identity) item.dataset.cvText = `${identity}-${reference.id}-${reference.revision}`;
      list.append(item);
    }
    return list;
  }

  function matchesConfirmedSave(save: OrderSave) {
    if (!recovery.accepts(save)) return false;
    // An unchanged result can observe another request's revision. Only the
    // request that appended it can also name it as a committed successor.
    if (save.outcome.state === 'committed') {
      const revision = save.outcome.revision;
      for (const prior of terminalSaves.values()) {
        if (prior.request.requestId !== save.request.requestId && prior.outcome.state === 'committed' &&
            prior.outcome.revision.ordinal === revision.ordinal) return false;
      }
    }
    const terminal = terminalSaves.get(save.request.requestId);
    return !terminal || (terminal.payloadDigest === save.payloadDigest && sameValue(terminal.request, save.request)
      && (save.outcome.state === 'pending' || sameValue(terminal.outcome, save.outcome)));
  }

  function reconcileSave(save: OrderSave) {
    const known = terminalSaves.get(save.request.requestId);
    if (known) return known;
    if (save.outcome.state !== 'pending') terminalSaves.set(save.request.requestId, save);
    return save;
  }

  retainedSaves = retainedSaves.map(reconcileSave);

  function recover(operation: PendingOrder) {
    if (busy || checkingRestoreSources || (confirming && !recovery.holdsEdits()) ||
        recovery.pending.get(operation.request.requestId) !== operation) return;
    confirming = false;
    if (!pending) readingOverLocalMoves = !omission && !restoration && (dirty() || !!moves.length);
    if (!readingOverLocalMoves) {
      const request = operation.request;
      order = [...(exactOperation(view.head.operation, request.parent) ? request.order : view.head.order)];
      omission = localPendingOmission(request);
      restoration = pendingRestoration(request);
    }
    pending = operation; sectionComparison = undefined; orderComparison = undefined;
    previewOmissionUndo = false; checkedReceipt = null; advisory = null;
    void checkPending('order-check', undefined, false, 'recover-save-' + operation.request.requestId);
  }

  function selectSave(projection: OrderSave) {
    if (selectingHeld() || !matchesConfirmedSave(projection)) return;
    const save = reconcileSave(projection);
    const outstanding = save.outcome.state === 'pending' && !recovery.kept(save, view);
    if (!readingOverLocalMoves) {
      omission = outstanding ? localPendingOmission(save.request) : undefined;
      restoration = outstanding ? pendingRestoration(save.request) : undefined;
    }
    previewOmissionUndo = false;
    advisory = null; sectionComparison = undefined; orderComparison = undefined;
    if (outstanding && passedDetailsChange(save.request, view)) {
      pending = null; checkedReceipt = null;
      if (!readingOverLocalMoves) order = [...view.head.order];
      sayCheck(`${passedWords} Check this save to recover its result.`);
      render('recover-save-' + save.request.requestId, `select-${save.request.requestId}`);
      return;
    }
    if (outstanding) {
      pending = recovery.pending.get(save.request.requestId) ?? null;
      if (!pending) return;
      checkedReceipt = null;
      if (!readingOverLocalMoves) order = [...(exactOperation(view.head.operation, save.request.parent) ? save.request.order : view.head.order)];
      sayCheck(`Pending ${pending.request.intent.kind === 'use_details' ? 'change of contact details' : 'order'} selected. ` +
        'Check this save to recover its result.');
    } else {
      pending = null;
      checkedReceipt = save;
      if (!readingOverLocalMoves) order = [...view.head.order];
      sayCheck(`${saveStatus(save)}. Check this save to confirm its receipt.`);
    }
    render('order-check', `select-${save.request.requestId}`);
  }

  function retirePage() {
    pageRead?.dispose(); pageRead = undefined; readingSaves = false;
  }

  async function readMoreSaves() {
    if (!nextSave || readingSaves || busy) return;
    const before = nextSave, previousMessage = operationMessage;
    pageMessage = '';
    readingSaves = true;
    render();
    const owner = pageRead = watchSaveRead(host, 'more-saves');
    const response = await service.history({
      goalId: binding.scope.context.selection.goalId, review: view.root, before,
    });
    if (disposed || owner !== pageRead || nextSave !== before) return;
    const known = new Set(retainedSaves.map(save => save.request.requestId));
    // Native supplies a cursor only after observing another request. An
    // empty continuation can mean the scope or its anchor has disappeared.
    const page = response.ok && validOrderPage(response.value, binding.scope, binding) && response.value.saves.length &&
      response.value.saves.every(save => !known.has(save.request.requestId) && matchesConfirmedSave(save)) &&
      validDraftSaveHistory(view, [...retainedSaves, ...response.value.saves]) &&
      recovery.consistent(view, { saves: [...retainedSaves, ...response.value.saves], nextBefore: response.value.nextBefore }) ? response.value : null;
    // Block a newly discovered pending change even if the person is still
    // copying a row. Publishing the new list can wait until they finish.
    if (page) {
      recovery.recordHistory(view, { saves: [...retainedSaves, ...page.saves], nextBefore: page.nextBefore });
      page.saves.forEach(save => recovery.observe(reconcileSave(save), view));
    }
    const release = owner.wait();
    if (release) await release;
    if (disposed || owner !== pageRead || nextSave !== before) return;
    const reveal = owner.owned() && previousMessage === operationMessage;
    retirePage();
    if (page) {
      retainedSaves.push(...page.saves.map(reconcileSave));
      nextSave = page.nextBefore;
      if (previousMessage === operationMessage) pageMessage = 'Older CV saves are ready to review.';
    } else pageMessage = !response.ok && isLaterVersion(response.reason) ? laterVersionWords
      : 'Older CV saves are unavailable. Try More CV saves again.';
    if (reveal) options.announce?.(pageMessage);
    const destination = page && reveal ? 'select-' + page.saves[0].request.requestId
      : nextSave ? 'more-saves' : 'saves-heading';
    render(destination, 'more-saves', false, reveal ? undefined : 'preserve');
  }

  function selectedDraftRange() {
    const selected = doc.getSelection();
    if (!mountedSection || !selected || selected.isCollapsed || !selected.rangeCount) return;
    const range = selected.getRangeAt(0);
    if (range.intersectsNode(mountedSection)) return range;
  }

  function waitForSelectedSection(index: number) {
    const range = selectedDraftRange();
    if (!range || !mountedSection) return;
    const status = mountedSection.querySelector('.feedback');
    const list = mountedSection.querySelector('.campaign-cv-sections');
    const readingStatus = status && range.intersectsNode(status);
    const active = doc.activeElement;
    let movesFocus = false;
    if (active && mountedSection.contains(active) && list && index >= 0) {
      const focus = doc.createRange();
      focus.selectNode(active);
      movesFocus = focus.comparePoint(list, index) <= 0;
    }
    // A boundary on the list itself loses its exact text match even when the insertion follows
    // the selected words. Unidentified wrappers cannot rejoin either, even after a refusal.
    const listChanges = index >= 0 && (range.startContainer === list || range.endContainer === list);
    const canRejoin = !listChanges && retainDraftSelection();
    if (canRejoin && !readingStatus && !movesFocus && (index < 0 || !list || range.comparePoint(list, index) > 0)) return;
    // A single paragraph can follow its exact occurrence if the person isn't reading it on screen.
    // Otherwise inserting before or through a range can move it or add unrelated words to a copy.
    if (canRejoin && !movesFocus && range.startContainer === range.endContainer && range.startContainer.parentElement?.dataset.cvParagraph) {
      const rect = range.getBoundingClientRect?.();
      if (!rect || rect.bottom <= 0 || rect.top >= (doc.defaultView?.innerHeight ?? 0)) return;
    }
    const wait = new AbortController();
    deferredRestore = wait;
    const notice = index < 0 ? 'Clear the selection to review the source check.'
      : 'Source verified. Clear the selection to review the placement.';
    if (orderProgress?.current() !== false) orderProgress = say(notice);
    else record(notice);
    if (status && !readingStatus) status.textContent = notice;
    else {
      const note = doc.createElement('p');
      note.textContent = notice;
      if (!options.announce) note.setAttribute('role', 'status');
      mountedSection.append(note);
    }
    return new Promise<void>(resolve => {
      wait.signal.addEventListener('abort', () => resolve(), { once: true });
      doc.addEventListener('selectionchange', () => {
        if (!selectedDraftRange()) wait.abort();
      }, { signal: wait.signal });
    });
  }

  // Once the selection clears, keep a later visible control at its reading position if the
  // insertion would push it out of the window. Never pull an offscreen control back into view.
  function keepVisibleFocus() {
    const key = focused(), before = doc.activeElement?.getBoundingClientRect();
    const height = doc.defaultView?.innerHeight ?? 0;
    if (!doc.hasFocus() || !key || !before?.height || before.top < 0 || before.bottom > height) return;
    return () => {
      if (focused() !== key || !doc.hasFocus()) return;
      const after = doc.activeElement?.getBoundingClientRect();
      if (after && (after.top < 0 || after.bottom > height)) {
        (doc.scrollingElement ?? doc.documentElement).scrollTop += after.top - before.top;
      }
    };
  }

  async function restoreSection(target: FactReference) {
    const original = view.membershipRoot;
    if (editsHeld() || membershipHeld() || dirty() || !original || !savedBlock(target) || !options.verifyRestoreSources) return;
    checkingRestoreSources = true;
    const identity = () => ({ binding: view.binding, root: view.root, parent: view.head, material: view.review.contentDigest,
      source: view.membershipRoot?.operation, content: view.membershipRoot?.contentDigest, block: savedBlock(target) });
    const expected = structuredClone(identity());
    const applicable = () => !pending && !membershipHeld() && !dirty() && sameValue(expected, identity());
    const origin = `restore-section-${target.id}`;
    const publish = feedback.begin();
    orderProgress = say('Checking original CV sources…'); render(undefined, undefined, false, 'preserve');
    const reader = restoreSourceRead = watchSaveRead(host, origin, false, true);
    const verified = await options.verifyRestoreSources(original).catch(() => false);
    let press = reader.wait(() => true);
    while (press) {
      await press;
      press = reader.wait(() => true);
    }
    if (disposed || mountedSection?.parentElement !== host) {
      reader.dispose(); restoreSourceRead = undefined;
      retireOrderProgress();
      return;
    }
    const proposed = verified && applicable() ? suggestedOrder(target) : undefined;
    const index = proposed?.findIndex(ref => sameSection(ref, target)) ?? -1;
    const release = waitForSelectedSection(index);
    if (release) {
      await release;
      deferredRestore = undefined;
    }
    // Measure before retiring the observer or changing the rendered nodes.
    const reveal = !release && feedback.current() && reader.owned() && doc.getSelection()?.isCollapsed !== false;
    const later = !reveal && !release && focused() !== origin ? { keepVisible: reader.keepOrderReaderPosition() } : undefined;
    reader.dispose(); restoreSourceRead = undefined;
    const current = finishOrderProgress();
    if (disposed || mountedSection?.parentElement !== host) return;
    checkingRestoreSources = false;
    if (!reveal) feedback.retire();
    if (!proposed || !applicable()) {
      feedback.retire();
      fileReview = null;
      const report = current ? say : record;
      report('Original source could not be verified. The section remains omitted. Check again or return to document preparation.',
        reveal ? undefined : 'Original source could not be verified. Try again or go back.');
      render(undefined, undefined, false, 'preserve', undefined, later); return;
    }
    const keepFocus = release && keepVisibleFocus();
    order = proposed;
    restoration = target;
    const position = index + 1, count = order.length;
    const announcement = `Section restored to position ${position} of ${count}. Unsaved change.`;
    reportOrder(`${sourceCue(target)} restored to ${placement(order, index)}. Unsaved change.`,
      { outcome: 'section_restored', position, count }, () => {
        render(`section-${target.id}`, origin, false, reveal ? undefined : 'preserve', undefined, later);
        keepFocus?.();
      }, publish, { announcement, summary: reveal ? undefined : announcement });
  }
  function undoRestoration() {
    if (!restoration) return;
    const target = restoration;
    order = [...view.head.order];
    moves = moves.filter(move => sameGroups(move.order, order));
    restoration = undefined;
    reportOrder(`${sourceCue(target)} remains omitted. Saved order restored.`, { outcome: 'section_restoration_undone' },
      () => render(`restore-section-${target.id}`, 'undo-restoration'), undefined,
      { announcement: 'Section remains omitted. Saved order restored.' });
  }

  function omitSection(target: FactReference) {
    const index = order.findIndex(ref => sameSection(ref, target));
    if (editsHeld() || membershipHeld() || omission || restoration || index < 0) return;
    retireOrdinaryReview();
    omission = { target, orderAtOmission: [...order] };
    order = withoutSection(order, target);
    const neighbor = order[index] ?? order[index - 1];
    reportOrder(`${sourceCue(target)} omitted from this CV. Unsaved change.`, { outcome: 'section_omitted' },
      () => render(neighbor ? `section-${neighbor.id}` : 'omitted-sections', `omit-${target.id}`), undefined,
      { announcement: 'Section omitted from this CV. Unsaved change.' });
  }

  function undoOmission() {
    if (!omission) return;
    if (sameOrder(withoutSection(omission.orderAtOmission, omission.target), order)) { applyOmissionUndo(); return; }
    previewOmissionUndo = true;
    say('The included order changed. Review where to put the omitted section.');
    render('confirm-undo-omission', 'undo-omission');
  }

  function applyOmissionUndo() {
    if (!omission) return;
    const original = omission;
    const insert = (references: FactReference[]) => {
      const result = [...references];
      result.splice(restoredPosition(references, original), 0, original.target);
      return result;
    };
    // Later local Move snapshots must still undo those moves after the block returns.
    moves = moves.map(move => sameGroups(move.order, order) ? { ...move, order: insert(move.order) } : move);
    order = insert(order);
    omission = undefined;
    const origin = previewOmissionUndo ? 'confirm-undo-omission' : 'undo-omission';
    previewOmissionUndo = false;
    const position = order.findIndex(ref => sameSection(ref, original.target)) + 1, count = order.length;
    const orderState = dirty() ? 'unsaved' : 'saved_order_restored';
    const result = `returned to position ${position} of ${count}. ${orderState === 'unsaved' ? 'Unsaved order.' : 'Saved order restored.'}`;
    reportOrder(`${sourceCue(original.target)} ${result}`, { outcome: 'section_omission_undone', position, count, order: orderState },
      () => render(`section-${original.target.id}`, origin), undefined, { announcement: `Section ${result}` });
  }

  function applyMove(reference: FactReference, next: FactReference[]) {
    if (disposed || editsHeld() || reviewingFile) return false;
    const change = moveCvSection(order, reference, next);
    if (!change || (restoration && !isSectionInsertion(view.head.order, change.order, restoration))) return false;
    previewOmissionUndo = false;
    retireOrdinaryReview();
    moves.push(change.undo);
    order = change.order;
    return true;
  }

  function revealDroppedHeading(control: HTMLElement) {
    if (disposed || doc.hidden || !doc.hasFocus() || doc.activeElement !== control ||
        mountedSection?.parentElement !== host || !mountedSection.contains(control) || !control.isConnected ||
        control.closest('[hidden], [inert]') || doc.getSelection()?.isCollapsed === false) return;
    const scroll = doc.scrollingElement ?? doc.documentElement;
    const height = scroll.clientHeight || doc.defaultView?.innerHeight || 0;
    const bounds = control.getBoundingClientRect();
    if (!height || !bounds.height) return;
    const outline = 6; // The shared focus style adds a 3px outline and a 3px offset.
    const top = bounds.top - outline, bottom = bounds.bottom + outline;
    const position = scroll.scrollTop;
    // The browser may quantize scroll offsets before painting. Round toward
    // the clipped edge so the nearest whole CSS pixel clears the whole rail.
    const desired = top < 0 || bottom - top > height ? Math.floor(position + top)
      : bottom > height ? Math.ceil(position + bottom - height) : position;
    if (desired === position) return;
    const next = Math.max(0, Math.min(scroll.scrollHeight - height, desired));
    if (next !== position) scroll.scrollTop = next;
  }

  // An owned keyboard command can reveal a heading at the far end of a tall row.
  function renderMovement(target: string, origin: string) {
    const owned = focused() === origin;
    render(target, origin);
    const control = doc.activeElement;
    if (!owned || !doc.hasFocus() || focused() !== target || !(control instanceof HTMLElement)) return;
    const bounds = control.getBoundingClientRect();
    if (bounds.top < 6 || bounds.bottom > doc.defaultView!.innerHeight - 6) {
      control.scrollIntoView?.({ block: 'center', inline: 'nearest', behavior: 'instant' });
    }
  }

  function reportMove(before: FactReference[], moved: FactReference, outcome: 'moved' | 'undone', paint: () => void, release?: PointerEvent) {
    // Either adjacent button can place a restored section. Its own position
    // identifies the placement, independently of the focused button's row.
    const source = restoration ?? moved;
    const from = before.findIndex(ref => sameSection(ref, source)) + 1;
    const position = order.findIndex(ref => sameSection(ref, source)) + 1;
    const state = restoration ? 'unsaved_restoration' : dirty() ? 'unsaved' : 'saved_order_restored';
    const result = dirty() ? 'Unsaved order.' : 'Saved order restored.';
    const undo = outcome === 'undone' ? 'Move undone. ' : '';
    const description = restoration
      ? `Unsaved restoration · ${sourceCue(source)} · ${placement(order, position - 1)}.`
      : `${labelFor(source)} moved to position ${position} of ${order.length}. ${result}`;
    reportOrder(undo + description, { outcome, from, position, count: order.length, order: state }, paint, feedback.begin(release));
  }

  function move(reference: FactReference, step: -1 | 1) {
    const index = order.findIndex(item => sameSection(item, reference));
    const destination = index + step, item = order[index];
    if (!item || !canMove(index, step)) return;
    const next = [...order];
    [next[index], next[destination]] = [next[destination], next[index]];
    const before = order;
    if (!applyMove(item, next)) return;
    const action = `${step === -1 ? 'up' : 'down'}-${item.id}`;
    reportMove(before, item, 'moved', () =>
      renderMovement(canMove(destination, step) ? action : `section-${item.id}`, action));
  }

  function undo() {
    if (editsHeld() || !moves.length || !sameGroups(moves[moves.length - 1].order, order)) return;
    previewOmissionUndo = false;
    const prior = moves.pop();
    if (!prior) return;
    const before = order;
    retireOrdinaryReview();
    order = prior.order;
    reportMove(before, order.find(item => item.id === prior.id)!, 'undone', () => renderMovement(`section-${prior.id}`, 'undo'));
  }

  function knownRevisions() {
    const rows = [view.head, ...observedHeads.values()];
    if (view.previous) rows.push(view.previous);
    if (pending?.parent) rows.push(pending.parent);
    for (const operation of recovery.pending.values()) if (operation.observedHead) rows.push(operation.observedHead);
    for (const { outcome } of terminalSaves.values()) {
      if ('revision' in outcome) rows.push(outcome.revision);
    }
    return rows;
  }

  // A cold draft can expose an operation through a parent link without
  // supplying its full revision. Compare only the fields actually known.
  function agreesWithHistory(row: OrderRevision, receipt?: OrderRevision) {
    const agrees = (operation: OrderRevision['operation'], ordinal: number) => {
      const match = (candidate: OrderRevision['operation'], position: number) =>
        position === ordinal ? exactOperation(candidate, operation) : candidate.operationId !== operation.operationId;
      return match(row.operation, row.ordinal) && (!row.parent || match(row.parent, row.ordinal - 1));
    };
    return row.parent?.operationId !== row.operation.operationId && agrees(view.root, 1) &&
      [...knownRevisions(), receipt].every(known => !known || (
        agrees(known.operation, known.ordinal) && (!known.parent || agrees(known.parent, known.ordinal - 1)) &&
        (row.ordinal !== known.ordinal || sameValue(row, known))));
  }

  function currentHead(row: OrderRevision, receipt?: OrderRevision) {
    return agreesWithHistory(row, receipt) && knownRevisions().every(known =>
      row.ordinal >= known.ordinal && (!known.sectionMembershipDigest || !!row.sectionMembershipDigest) &&
      (!known.authoredWordingDigest || !!row.authoredWordingDigest));
  }

  async function reload(minimum = unsettledHeadReceipt) {
    const current = await readHead(view);
    if (!current || (minimum && (current.head.ordinal < minimum.ordinal || !currentHead(current.head, minimum) ||
        (current.previous && !agreesWithHistory(current.previous, minimum))))) return false;
    unsettledHeadReceipt = null;
    adoptCurrent(current, !minimum || readingOverLocalMoves);
    return true;
  }

  async function refreshHead(origin: string) {
    if (busy) return;
    ordinaryOrderCue = undefined;
    busy = true; render();
    const loaded = await reload();
    if (disposed) return;
    busy = false; refreshRequired = !loaded;
    if (loaded) releasePassedChange(pending);
    say(loaded ? `Current draft refreshed. Saved revision ${view.head.ordinal}.`
      : headNeedsLaterVersion ? laterVersionWords : 'The saved draft is unavailable. Try refreshing again.');
    render(loaded ? 'result' : origin, origin);
  }

  function watchSectionSave(origin: string, receipt?: OrderSave, reapplyingOrder = false, explicitCheck = false) {
    if (!saveRead && (origin === 'order-save' || reapplyingOrder || explicitCheck || pageRead || recovery.holdsEdits() ||
        (receipt && changesMembership(receipt.request.intent)) ||
        receipt?.request.intent.kind === 'reorder' ||
        (pending?.request.intent.kind === 'reorder' && options.verifyRestoreSources))) {
      laterWordingPosition = undefined;
      saveReadRequest = origin === 'order-save' && pending ? structuredClone(pending.request) : undefined;
      saveRead = watchSaveRead(host, origin, reapplyingOrder, explicitCheck);
    }
  }

  async function finishSectionRead(retainProgress?: (progress: StatusPublication) => boolean) {
    const observer = saveRead;
    laterWordingPosition = undefined;
    if (!observer) return finishOrderProgress();
    let release = observer.wait();
    while (release) {
      await release;
      if (saveRead !== observer) return false;
      release = observer.keepsOrderReader ? observer.wait() : undefined;
    }
    const owned = observer.owned();
    if (observer.keepsOrderReader) {
      fitLaterOrderReader = observer.keepOrderReaderPosition();
      const position = fitLaterOrderReader && observer.takeWordingPosition();
      if (position && saveReadRequest) laterWordingPosition = { request: saveReadRequest, position };
    }
    if (!owned) feedback.retire();
    const current = finishOrderProgress(laterWordingPosition ? retainProgress : undefined);
    observer.dispose(); saveRead = undefined; saveReadRequest = undefined;
    return owned && current;
  }

  function renderOrderResult(target: 'result' | 'order-check' | 'comparison', origin: string, request?: OrderRequest,
    reapplyingOrder = false, explicitCheck = false, steadyOrder = false, retireProgress?: () => void) {
    const orderSettlement = origin === 'order-save' || reapplyingOrder ? request : undefined;
    const wordingPosition = sameValue(request, laterWordingPosition?.request) ? laterWordingPosition?.position : undefined;
    laterWordingPosition = undefined;
    if (explicitCheck) {
      retireProgress?.();
      orderDecisionDestination = 'order-check';
      const owner = feedback.current() ? request : undefined;
      return render(owner ? target : undefined, origin, false, 'preserve', undefined,
        { waitingCheck: owner, keepVisible: fitLaterOrderReader });
    }
    if (!feedback.current() || orderSettlement && (doc.hidden || !doc.hasFocus())) {
      return render(undefined, undefined, false, 'preserve', orderSettlement, undefined, origin === 'order-save', undefined, wordingPosition, steadyOrder, retireProgress);
    }
    retireProgress?.();
    if (origin === 'order-save' && target !== 'comparison') orderDecisionDestination = target;
    render(target, origin);
  }

  async function confirmedReplacement(save: OrderSave, current: DraftView) {
    const link = recovery.reapplied.get(save.request.requestId);
    if (!link || conflictingHistory || !currentHead(current.head) ||
        !sameValue(view.head, current.head) || !sameValue(view.previous, current.previous)) return;
    const history = joinedRequests(current);
    if (!recovery.consistent(current, history) || !validDraftSaveHistory(current, history.saves) ||
        !provesReapplication(link, save, current, history)) return;
    const verified = await options.verifyRestoreSources?.(current.membershipRoot ?? current.review).catch(() => false);
    if (verified && !disposed && recovery.reapplied.get(save.request.requestId) === link) return () => {
      if (recovery.keepOrder(link.original, current, link.winner)) recovery.reapplied.delete(save.request.requestId);
    };
  }

  async function settled(result: OrderSave, origin: string, publish: PublishOrderResult,
    { keepCheck = false, reapplyingOrder = false, explicitCheck = false } = {}) {
    if (result.outcome.state === 'pending') return;
    const replacement = recovery.reapplied.has(result.request.requestId);
    let steadyOrder = false;
    let confirmedCue: SavedOrderCue | undefined;
    let deferredProgress: StatusPublication | undefined;
    const retireDeferredProgress = () => {
      if (!deferredProgress) return;
      const progress = deferredProgress;
      deferredProgress = undefined;
      retireOrderProgress(progress);
    };
    const ownsDeferredProgress = () => deferredProgress && orderProgress === deferredProgress && deferredProgress.current();
    const ordinaryParent = pending && sameValue(pending.request, result.request) ? pending.parent : undefined;
    const paint = () => {
      const target = keepCheck ? 'order-check' : 'result';
      if (replacement) orderDecisionDestination = target;
      ordinaryOrderCue = confirmedCue;
      try {
        renderOrderResult(target, origin, result.request, reapplyingOrder, explicitCheck, steadyOrder,
          deferredProgress ? retireDeferredProgress : undefined);
      } finally { retireDeferredProgress(); }
    };
    reconcileSave(result);
    recovery.observe(result, view);
    retainedSaves = retainedSaves.map(reconcileSave);
    if (result.outcome.state === 'refused') {
      recovery.reapplied.delete(result.request.requestId);
      if (changesMembership(result.request.intent)) {
        refusedProposal = result.request;
        refreshRequired = !await reload();
      }
      await finishSectionRead();
      if (disposed) return;
      pending = null; advisory = null; busy = false;
      checkedReceipt = keepCheck ? result : null;
      reportOrder(refreshRequired ? 'The save was refused. Refresh the saved CV draft to review your change.'
        : result.request.intent.kind === 'use_details' ? 'The change of contact details was refused. Review the saved draft and try again.'
        : 'The order was refused. Review the saved draft and try again.', { outcome: 'save_refused' },
        paint, publish);
      return;
    }
    const outcome = result.outcome;
    // Keep Check mounted until the exact receipt and then the active head have been read.
    const loaded = await reload(outcome.revision);
    const release = loaded ? await confirmedReplacement(result, view) : undefined;
    const canKeepOrderPosition = () => loaded && outcome.state === 'committed' && result.request.intent.kind === 'reorder' && origin === 'order-save' &&
      !reapplyingOrder && !explicitCheck && !keepCheck && !!ordinaryParent && sameValue(view.previous, ordinaryParent) &&
      sameValue(view.head, outcome.revision) && exactOperation(view.head.parent, result.request.parent) && sameValue(view.binding, result.request.binding) &&
      sameOrder(view.head.order, result.request.order) && sameOrder(order, result.request.order);
    try {
      await finishSectionRead(progress => {
        if (disposed || mountedSection?.parentElement !== host || !canKeepOrderPosition() ||
            !sameValue(result.request, laterWordingPosition?.request)) return false;
        deferredProgress = progress;
        return true;
      });
      if (disposed) return;
      release?.();
      const submission = savingOrderCue();
      busy = false; refreshRequired = !loaded; advisory = null;
      if (!loaded) unsettledHeadReceipt = outcome.revision;
      pending = null;
      checkedReceipt = keepCheck ? result : null;
      const receipt = outcome.state === 'unchanged'
        ? result.request.intent.kind === 'use_details' ? 'Contact details unchanged.' : 'Order unchanged.'
        : `Saved revision ${outcome.revision.ordinal}${result.request.intent.kind === 'use_details' ? ' with changed contact details' : ''}.`;
      const newer = loaded && view.head.ordinal > outcome.revision.ordinal;
      steadyOrder = canKeepOrderPosition();
      if (steadyOrder && submission && !conflictingHistory &&
          submission.digest === result.payloadDigest && sameValue(submission.request, result.request) &&
          sameValue(submission.parent, ordinaryParent)) {
        confirmedCue = { state: 'saved', request: submission.request, root: submission.root, revision: structuredClone(outcome.revision) };
      }
      if (!steadyOrder || !ownsDeferredProgress()) retireDeferredProgress();
      const message = !loaded ? `${receipt} The current draft could not be refreshed. You can try refreshing again.`
        : newer ? `${receipt} A newer revision is current.` : receipt;
      const input: CvOrderOutcome = outcome.state === 'unchanged' ? { outcome: 'save_unchanged' }
        : { outcome: !loaded ? 'revision_head_unavailable' : newer ? 'revision_superseded' : 'revision_saved',
          revision: outcome.revision.ordinal };
      reportOrder(message, input, paint, publish);
    } finally { retireDeferredProgress(); }
  }

  // The Check still belongs to this receipt after its provisional link
  // has been released. An exact receipt alone cannot establish today's head.
  function terminalOrderResult(save: OrderSave, observed: boolean, missing: boolean, current: DraftView | null) {
    const { outcome } = save;
    const result = (text: string, input: CvOrderOutcome) => ({ text, input });
    if (!observed || outcome.state === 'pending') {
      return result(missing ? 'No record was found for this exact save. Check again.'
        : 'The recorded result could not be read. Check this save again.', { outcome: 'save_unconfirmed' });
    }
    const receipt = saveStatus(save) + '.';
    if (outcome.state === 'refused') return result(receipt, { outcome: 'save_refused' });
    const revision = outcome.revision.ordinal;
    const newer = (current ?? view).head.ordinal > revision;
    const same = current && sameValue(current.head, outcome.revision);
    const text = newer ? receipt + ' A newer revision is current.'
      : same ? receipt : receipt + ' The current revision could not be verified.';
    return result(text, outcome.state === 'unchanged' ? { outcome: 'save_unchanged' }
      : { outcome: newer ? 'revision_superseded' : same ? 'revision_saved' : 'revision_head_unavailable', revision });
  }

  async function checkTerminal(save: OrderSave) {
    if (busy) return;
    const publish = save.request.intent.kind === 'reorder' ? feedback.begin() : undefined;
    busy = true; orderProgress = sayCheck(checkingWords(save.request)); render();
    watchSectionSave('order-check', save);
    const response = await service.check({ binding, requestId: save.request.requestId });
    if (disposed) return;
    const result = response.ok && validOrderCheck(response.value, save.request, save.payloadDigest) ? response.value : null;
    // A lost reply can first surface as a terminal row after Back. Only
    // this exact Check can confirm the replacement, never opening its row.
    const replacement = recovery.reapplied.has(save.request.requestId);
    const exact = !!publish && sameValue(result?.save, save) && matchesOrderParent(save);
    const current = replacement && exact ? await readHead(view) : null;
    const release = current ? await confirmedReplacement(save, current) : undefined;
    const owned = await finishSectionRead();
    if (disposed) return;
    release?.();
    busy = false;
    if (publish) {
      const outcome = terminalOrderResult(save, exact, result?.observation === 'unobserved', current);
      reportOrder(outcome.text, outcome.input, () => {
        orderDecisionDestination = 'order-check';
        renderOrderResult('order-check', 'order-check');
      }, publish);
      return;
    }
    sayCheck(sameValue(result?.save?.outcome, save.outcome) ? `${saveStatus(save)}.`
      : result?.observation === 'unobserved' ? 'No record was found for this exact save. Check again.'
        : !response.ok && isLaterVersion(response.reason) ? laterVersionWords
        : 'The recorded result could not be read. Check this save again.', owned);
    render(undefined, undefined, false, owned ? undefined : 'preserve');
  }

  async function start(next: FactReference[], parent: OrderRevision, intent: OrderIntent, origin: string, trigger?: HTMLButtonElement) {
    if (busy || recovery.holdsEdits() || (changesMembership(intent) && membershipHeld()) ||
        (pending && origin !== 'reapply') || !draftAllows(intent, parent, next) ||
        (origin === 'save-restoration' && (!restoration || intent.kind !== 'restore_section' || !sameSection(restoration, intent.target))) ||
        (origin === 'save-omission' && (!omission || !sameOrder(omission.orderAtOmission, parent.order)))) return;
    const request = { binding, requestId: options.makeId(), parent: parent.operation, order: [...next], intent };
    if (recovery.used(request.requestId) || terminalSaves.has(request.requestId)) return;
    const triggerIdentity = trigger && saveControlIdentity.get(trigger);
    const ordinarySaveEntry: OrdinarySaveEntry | undefined = origin === 'order-save' && intent.kind === 'reorder' &&
      trigger && triggerIdentity && mountedSection?.parentElement === host && host.isConnected &&
      doc.hasFocus() && !doc.hidden && doc.activeElement === trigger && doc.getSelection()?.isCollapsed &&
      mountedSection.contains(trigger) && trigger.dataset.cvFocus === 'order-save' &&
      mountedSection.querySelectorAll('button[data-cv-focus="order-save"]').length === 1 &&
      actionsFor.get(trigger)?.disabled() === false && !trigger.hasAttribute('aria-disabled') &&
      !!request.binding.draftId && !!request.parent.operationId && !!request.parent.reviewDigest &&
      sameValue(binding, view.binding) && sameValue(parent, view.head) && sameOrder(next, order) &&
      triggerIdentity.generation === renderGeneration && sameValue(triggerIdentity.binding, request.binding) &&
      exactOperation(triggerIdentity.parent, request.parent) &&
      sameOrder(triggerIdentity.order, request.order)
      ? { trigger, section: mountedSection, request, parent: structuredClone(parent), generation: renderGeneration } : undefined;
    const original = origin === 'reapply' && pending?.request.intent.kind === 'reorder' && pending.digest &&
      orderComparison?.ready && sameValue(orderComparison.head, parent) && sameValue(view.head, parent) &&
      sameOrder(next, pending.request.order) && maySubmit(pending) ? pending : undefined;
    readingOverLocalMoves = false;
    pending = recovery.remember(request, view); pending.parent = parent;
    // Pair before dispatch. A matching order, another successful save or
    // opening History later must never reconstruct this deliberate link.
    if (original?.digest) recovery.reapplied.set(request.requestId, {
      original, originalDigest: original.digest, replacement: pending,
      winner: structuredClone(parent), previous: structuredClone(view.previous),
    });
    advisory = null; orderComparison = undefined; order = [...next]; checkedReceipt = null; busy = true;
    const recoveryFocus = intent.kind === 'omit_section' || intent.kind === 'restore_section' || origin === 'confirm-restore' || origin === 'reapply' ? 'order-check' : origin;
    const publish = feedback.begin();
    orderProgress = sayCheck(intent.kind === 'restore_section' ? 'Saving restoration…' : intent.kind === 'omit_section' ? 'Saving omission…'
      : intent.kind === 'use_details' ? 'Saving your contact details to the CV…' : 'Saving order…');
    if (origin === 'order-save' && intent.kind === 'reorder') {
      ordinaryOrderCue = { state: 'saving', request: structuredClone(request), root: structuredClone(view.root),
        parent: structuredClone(parent), operation: pending };
    }
    const reapplyingOrder = origin === 'reapply';
    render(recoveryFocus, origin, false, undefined, undefined, undefined, false, ordinarySaveEntry);
    watchSectionSave(recoveryFocus, undefined, reapplyingOrder);
    const result = await service.stage(request);
    if (disposed) return;
    const contactRefusal = !result.ok && intent.kind === 'use_details' && Object.hasOwn(contactStageRefusals, result.reason)
      ? contactStageRefusals[result.reason] : undefined;
    if (contactRefusal) {
      // Refused before anything was recorded, so there is no save to check.
      recovery.pending.delete(request.requestId);
      await finishSectionRead();
      if (disposed) return;
      pending = null; advisory = null; busy = false;
      contactNotices.refresh();
      reportOrder(contactRefusal, { outcome: 'save_refused' },
        () => renderOrderResult('result', recoveryFocus, request), publish);
      return;
    }
    if (!result.ok || !validOrderSave(result.value, binding, request) || !matchesOrderParent(result.value)) {
      if (!result.ok && result.reason === 'stale_evidence' && changesMembership(intent)) pending.declined = true;
      await finishSectionRead();
      if (disposed) return;
      busy = false;
      const text = !result.ok && isLaterVersion(result.reason) ? laterVersionWords
        : intent.kind === 'restore_section' && !result.ok && ['stale_evidence', 'review_unavailable'].includes(result.reason)
        ? 'Original source could not be verified. Your restoration is retained. Check this save before continuing.'
        : 'The order save is unconfirmed. Check this save before continuing.';
      reportOrder(text, { outcome: 'save_unconfirmed' }, () => renderOrderResult('order-check', recoveryFocus, request, reapplyingOrder), publish);
      return;
    }
    const submission = savingOrderCue();
    pending.digest = result.value.payloadDigest;
    if (submission) submission.digest = pending.digest;
    if (result.value.outcome.state !== 'pending') {
      await settled(result.value, recoveryFocus, publish, { reapplyingOrder }); return;
    }
    await submit(request, result.value.payloadDigest, recoveryFocus, publish, reapplyingOrder);
  }

  // A reorder of included sections cannot discard membership or change an authored
  // occurrence. Recheck the same parent for direct, continued and recovered saves.
  function matchesOrderParent(save: OrderSave, observedHead?: OrderRevision | null) {
    const { request, outcome } = save;
    const positions = knownRevisions();
    const matchesParent = (operation: OrderRevision['operation']) =>
      operation.operationId !== request.parent.operationId || exactOperation(operation, request.parent);
    if (!matchesConfirmedSave(save) || !matchesParent(view.root) || positions.some(row => !matchesParent(row.operation) ||
        (row.parent && !matchesParent(row.parent))) || (observedHead && !currentHead(observedHead))) return false;
    if (outcome.state === 'pending' || outcome.state === 'refused') return true;
    const next = outcome.revision;
    if (!agreesWithHistory(next)) return false;
    if (outcome.state === 'unchanged') return true;
    const parent = positions.find(row => exactOperation(row.operation, request.parent));
    // The root always occupies revision one and precedes any wording or
    // membership change, even after it has left the two-row draft view.
    if (!parent && !exactOperation(view.root, request.parent)) return true;
    if (next.ordinal !== (parent?.ordinal ?? 1) + 1 ||
        next.authoredWordingDigest !== parent?.authoredWordingDigest) return false;
    // Only the first omission can introduce section membership. A reorder
    // cannot add wording or claim that a previously included section was hidden.
    if (!parent?.sectionMembershipDigest) return request.intent.kind === 'omit_section'
      ? !!next.sectionMembershipDigest : !next.sectionMembershipDigest;
    return !!next.sectionMembershipDigest &&
      (next.sectionMembershipDigest === parent.sectionMembershipDigest) === sameOrder(next.order, parent.order);
  }

  async function submit(request: OrderRequest, digest: string, origin: string, publish: PublishOrderResult, reapplyingOrder = false) {
    // A user-requested older page can reveal a section change while the
    // order is being admitted. Keep both IDs without issuing the next write.
    if (!pending || !maySubmit(pending) || pending.digest !== digest || !sameValue(pending.request, request)) {
      await finishSectionRead();
      if (disposed) return;
      busy = false; advisory = null;
      reportOrder('Your order is pending. Check the unconfirmed section change first.', { outcome: 'save_pending' },
        () => renderOrderResult('order-check', origin, request, reapplyingOrder), publish);
      return;
    }
    const result = await service.save({ binding, requestId: request.requestId, payloadDigest: digest });
    if (disposed) return;
    const receipt = result.ok && validOrderSave(result.value, binding, request, digest) && matchesOrderParent(result.value)
      ? result.value : null;
    if (receipt && receipt.outcome.state !== 'pending') {
      await settled(receipt, origin, publish, { reapplyingOrder }); return;
    }
    if (!result.ok && result.reason === 'stale_parent') {
      busy = false; await checkPending(origin, publish, reapplyingOrder, null); return;
    }
    await finishSectionRead();
    if (disposed) return;
    busy = false; advisory = null;
    const named = request.intent.kind === 'use_details' ? 'change of contact details' : 'order save';
    const text = receipt ? `This ${named} is pending. Check this save before continuing.`
      : !result.ok && isLaterVersion(result.reason) ? laterVersionWords
      : !result.ok && result.reason === 'stale_evidence'
        ? `Source evidence changed. ${retainedWords(request)}`
        : `The ${named} is unconfirmed. Check this save before continuing.`;
    reportOrder(text, { outcome: receipt ? 'save_pending' : 'save_unconfirmed' }, () => renderOrderResult('order-check', origin, request, reapplyingOrder), publish);
  }

  async function noAdmission(operation: PendingOrder) {
    const prefix = 'No record was found for this exact save. ';
    const unresolved = prefix + 'This save is still unconfirmed. Your proposal is retained. Check again or go back.';
    if (!operation.declined || operation.digest || !operation.parent) return unresolved;
    const current = await readHead(view);
    if (!current || !currentHead(current.head) || !validDraftSaveHistory(current, current.requests.saves)) return unresolved;
    // Even a conflicting sequence can disprove the absence of the exact
    // request. It cannot establish that an unrelated operation is pending.
    const exact = current.requests.saves.find(save => save.request.requestId === operation.request.requestId);
    if (exact) recovery.witness(exact, current);
    if (!sameValue(operation.parent, current.head) || !recovery.consistent(current, current.requests)) return unresolved;
    current.requests.saves.forEach(save => recovery.witness(reconcileSave(save), current));
    recovery.recordHistory(current, current.requests);
    if (current.requests.nextBefore) {
      retirePage();
      retainedSaves = current.requests.saves.map(reconcileSave);
      nextSave = current.requests.nextBefore;
      return unresolved;
    }
    if (operation.digest || retainedSaves.some(known => !current.requests.saves.some(row => sameValue(row, known)))) return unresolved;
    // Unobserved Check has no live source advisory. The historical draft
    // corroborates the refusal but cannot authorize a second submission.
    return prefix + 'The earlier attempt was declined. Your proposal is retained. Current eligibility cannot be verified here. Check again or go back.';
  }

  // Reuse a deliberately paged continuation only behind the very same
  // verified first page. A different cursor always starts a new chain.
  function joinedRequests(current: DraftView) {
    const first = current.requests;
    if (first.nextBefore && retainedSaves.length > first.saves.length &&
        sameValue(first.saves, retainedSaves.slice(0, first.saves.length)) &&
        validDraftSaveHistory(current, retainedSaves)) return { saves: retainedSaves, nextBefore: nextSave };
    return first;
  }

  // Only the passive comparison can admit a newly returned sibling.
  // This requires a complete current membership and immutable original.
  async function checkWithCurrentDraft(reply: OrderCheck | null, operation: PendingOrder) {
    const { request, digest } = operation;
    if (reply && validOrderCheck(reply, request, digest)) return { checked: reply };
    if (request.intent.kind !== 'restore' && reply?.save?.outcome?.state === 'pending' &&
        reply.advisory?.head?.sectionMembershipDigest && validOrderSave(reply.save, binding, request, digest) &&
        !exactOperation(reply.advisory.head.operation, request.parent)) {
      const measured = await readHead(view);
      if (measured) {
        const proof = request.intent.kind === 'reorder' ? { ...measured, requests: joinedRequests(measured) } : measured;
        if (validOrderCheck(reply, request, digest, false, proof)) return { checked: reply, measured };
      }
    }
    return { checked: null };
  }

  async function readOrderWinner(operation: PendingOrder, advice: OrderAdvisory, measured?: DraftView) {
    const current = measured ?? await readHead(view);
    if (!current || !sameValue(current.head, advice.head) || !currentHead(current.head) ||
        !current.previous || !agreesWithHistory(current.previous) ||
        (sameValue(view.head, current.head) && !sameValue(view.previous, current.previous)) ||
        !validDraftSaveHistory(current, current.requests.saves)) return;
    const history = joinedRequests(current);
    if (!recovery.consistent(current, history)) return;
    history.saves.forEach(save => recovery.witness(reconcileSave(save), current));
    if (!history.nextBefore && !supersededOrder(operation, current, history)) return;
    const verified = !history.nextBefore && advice.evidence === 'current' &&
      await options.verifyRestoreSources?.(current.membershipRoot ?? current.review).catch(() => false);
    if (disposed || pending !== operation) return;
    return { current, history, ready: verified === true };
  }

  async function keepSavedOrder() {
    const operation = pending, comparison = orderComparison;
    if (busy || !operation || operation.request.intent.kind !== 'reorder' || !comparison?.ready ||
        !sameValue(comparison.head, conflict()) || !sameValue(comparison.head, view.head)) return;
    const origin = 'keep-saved';
    const renew = recovery.recheckChoice(operation);
    busy = true;
    record('Checking the saved revision…'); render(undefined, undefined, false, 'preserve');
    watchSectionSave(origin);
    // Recheck the original admission and its live advisory. A historical
    // draft by itself cannot establish source eligibility for this choice.
    const response = await service.check({ binding, requestId: operation.request.requestId });
    if (disposed) return;
    const { checked, measured } = await checkWithCurrentDraft(response.ok ? response.value : null, operation);
    if (disposed) return;
    const advice = checked?.save?.outcome.state === 'pending' && matchesOrderParent(checked.save, checked.advisory?.head)
      ? checked.advisory : null;
    if (advice?.head) {
      observedHeads.set(advice.head.ordinal, advice.head);
      operation.observedHead = structuredClone(advice.head);
    }
    const proof = advice?.evidence === 'current' && sameValue(advice.head, comparison.head)
      ? await readOrderWinner(operation, advice, measured) : undefined;
    const read = saveRead;
    const owned = await finishSectionRead();
    if (disposed || operation !== pending) return;
    const newer = !owned && read?.keepFocus();
    const finish = (target: 'order-check' | 'result') => {
      const id = operation.request.requestId;
      if (newer && recovery.pending.get(id) === operation) {
        const key = target === 'result' ? 'recover-save-' + id : 'order-check';
        render(key, newer.key, false, 'preserve');
        if (key !== newer.key) fitOrderCheck(host, key, newer.before);
      } else render(target, origin, false, owned ? undefined : 'preserve');
    };
    busy = false;
    if (!proof?.ready || (renew && !renew()) || !recovery.keepOrder(operation, proof.current)) {
      advisory = { evidence: 'unavailable', head: comparison.head };
      orderComparison = { head: comparison.head, ready: false };
      record('The saved order could not be verified. Check this save again or go back.');
      checkFeedback = true;
      orderDecisionDestination = 'order-check';
      finish('order-check');
      return;
    }
    pending = null; advisory = null; checkedReceipt = null; orderComparison = undefined;
    adoptCurrent(proof.current, readingOverLocalMoves);
    retainedSaves = proof.history.saves.map(reconcileSave); nextSave = proof.history.nextBefore;
    readingOverLocalMoves = false;
    // The existing result heading owns the local decision. There is no
    // order Save to announce, and a live region would repeat the heading.
    record('Kept saved revision ' + view.head.ordinal + '. Your earlier order stays pending in CV saves.');
    orderDecisionDestination = owned ? 'kept' : 'result';
    finish('result');
  }

  async function compareWinner(operation: PendingOrder, advice: OrderAdvisory, measured?: DraftView) {
    const { request } = operation;
    const current = measured ?? await readHead(view);
    if (!current || !sameValue(current.head, advice.head) || !currentHead(current.head) ||
        (current.previous && !agreesWithHistory(current.previous)) ||
        !validDraftSaveHistory(current, current.requests.saves)) return;
    const history = joinedRequests(current);
    const record = history.saves.find(row => row.request.requestId === request.requestId);
    const coherent = recovery.consistent(current, history);
    if (coherent) history.saves.forEach(save => recovery.witness(reconcileSave(save), current));
    const earlier = operation.material ?? (exactOperation(request.parent, current.root) ? current.membershipRoot : undefined)
      ?? await options.readEarlierSection?.(request.parent).catch(() => undefined);
    if (!earlier || disposed) return;
    const parent = [current.previous, ...knownRevisions()].find(row => row && exactOperation(row.operation, request.parent));
    const comparison = compareSections(operation, earlier, current, parent ?? undefined, options.reviewIsValid);
    if (!comparison) return;
    const confirmed = record?.outcome.state === 'pending' && sameValue(record.request, request) &&
      record.payloadDigest === operation.digest;
    if (!coherent || (!confirmed && (record || !history.nextBefore))) return comparison;
    const original = current.membershipRoot ?? current.review;
    const verified = confirmed && advice.evidence === 'current' &&
      await options.verifyRestoreSources?.(original).catch(() => false);
    if (disposed || pending !== operation) return;
    // The full current read is authoritative for the working copy. Keep the
    // old body bound to the outstanding request rather than assigning its order.
    operation.material ??= structuredClone(earlier);
    adoptCurrent(current, readingOverLocalMoves);
    retainedSaves = history.saves.map(reconcileSave); nextSave = history.nextBefore;
    comparison.ready = verified === true && !conflictingHistory;
    return comparison;
  }

  async function reviewWinner(prepare: boolean) {
    const operation = pending, comparison = sectionComparison;
    if (busy || !operation || !comparison?.ready || !changesMembership(operation.request.intent) ||
        !sameValue(comparison.head, conflict()) || !sameValue(comparison.head, view.head) ||
        (prepare && !mayPrepare())) return;
    const { intent } = operation.request, restore = intent.kind === 'restore_section';
    const action = restore ? 'restoration' : 'omission';
    const origin = prepare ? 'review-' + action : 'keep-saved';
    busy = true;
    record('Checking the saved revision…'); render(undefined, undefined, false, 'preserve');
    watchSectionSave(origin);
    const current = await readHead(view);
    if (disposed || operation !== pending) return;
    const sameWinner = current && sameValue(current.head, comparison.head) && currentHead(current.head) &&
      sameValue(current.previous, view.previous) && (!current.previous || agreesWithHistory(current.previous)) &&
      validDraftSaveHistory(current, current.requests.saves) && recovery.consistent(current, current.requests);
    const history = sameWinner ? joinedRequests(current) : null;
    if (history && current) history.saves.forEach(save => recovery.witness(reconcileSave(save), current));
    const exact = history?.saves.some(save => save.outcome.state === 'pending' &&
      sameValue(save.request, operation.request) && save.payloadDigest === operation.digest);
    const verified = current && exact && (!prepare || (!history?.nextBefore && mayPrepare() &&
      await options.verifyRestoreSources?.(current.membershipRoot ?? current.review).catch(() => false)));
    const owned = await finishSectionRead();
    if (disposed || operation !== pending) return;
    busy = false;
    const announce = owned ? say : record;
    if (!verified || !current || !history || (prepare && !mayPrepare()) || !recovery.keep(operation, current.head)) {
      sectionComparison = undefined;
      sayCheck('The section comparison is incomplete. Check this save again or go back.', owned);
      render('order-check', origin, false, owned ? undefined : 'preserve');
      return;
    }
    // Dismiss only this superseded proposal. Its native save remains in
    // History. Nothing here submits, continues, or changes the earlier ID.
    pending = null; advisory = null; sectionComparison = undefined; checkedReceipt = null;
    adoptCurrent(current, readingOverLocalMoves);
    retainedSaves = history.saves.map(reconcileSave); nextSave = history.nextBefore;
    readingOverLocalMoves = false;
    if (prepare && comparison.proposal) {
      order = [...comparison.proposal];
      if (restore) restoration = intent.target;
      else omission = { target: intent.target, orderAtOmission: [...current.head.order] };
      announce('Review your unsaved ' + action + ' against revision ' + current.head.ordinal + '.');
      render(restore ? 'section-' + intent.target.id : 'save-omission', origin, false, owned ? undefined : 'preserve');
    } else {
      announce('Kept saved revision ' + current.head.ordinal + '. The earlier request remains in CV saves.');
      render('result', origin, false, owned ? undefined : 'preserve');
    }
  }

  async function checkPending(origin = 'order-check', publish = feedback.begin(), reapplyingOrder = false,
    source: string | null = 'order-check') {
    if (!pending || busy) return;
    const operation = pending;
    if (origin !== 'order-save') ordinaryOrderCue = undefined;
    const renew = recovery.recheckChoice(operation);
    busy = true; advisory = null; sectionComparison = undefined; orderComparison = undefined; checkingFromContinue = origin === 'continue';
    // A stale parent continues the same order decision. Keep its progress
    // publication and the control that owns the reading checkpoint.
    if (origin !== 'order-save' && !reapplyingOrder && feedback.current() && orderProgress?.current() !== false) {
      orderProgress = sayCheck(checkingWords(operation.request));
      if (source) {
        orderDecisionDestination = 'order-check';
        render('order-check', source, false, 'preserve', undefined, { waitingCheck: operation.request });
      } else render();
    }
    watchSectionSave(origin, undefined, false, !!source);
    const result = await service.check({ binding, requestId: operation.request.requestId });
    if (disposed) return;
    checkingFromContinue = false;
    const { request } = operation;
    const { checked, measured } = await checkWithCurrentDraft(result.ok ? result.value : null, operation);
    if (disposed) return;
    let message: string;
    let outcome: 'save_pending' | 'save_superseded' | 'save_unconfirmed' = 'save_unconfirmed';
    if (checked?.save && matchesOrderParent(checked.save, checked.advisory?.head)) {
      const observed = checked.save;
      if (observed.outcome.state !== 'pending') {
        busy = true;
        await settled(observed, origin, publish, { keepCheck: origin === 'order-check', reapplyingOrder, explicitCheck: !!source }); return;
      }
      pending.digest = observed.payloadDigest;
      advisory = checked.advisory;
      if (advisory?.head) {
        observedHeads.set(advisory.head.ordinal, advisory.head);
        if (request.intent.kind !== 'restore') operation.observedHead = structuredClone(advisory.head);
      }
      const winner = conflict();
      outcome = winner ? 'save_superseded' : 'save_pending';
      if (winner && request.intent.kind === 'use_details') {
        // It can never be saved now, so it stops holding this editor and the current CV takes its place.
        const loaded = await reload(winner);
        if (disposed) return;
        refreshRequired = !loaded;
        pending = null; advisory = null; readingOverLocalMoves = false;
        message = 'The CV was saved again before this change of contact details, so the change can no longer be saved.' +
          (loaded ? '' : ' Refresh the saved CV draft to go on.');
      } else if (winner) {
        if (changesMembership(request.intent) && advisory) {
          sectionComparison = await compareWinner(operation, advisory, measured);
          if (disposed) return;
        } else if (request.intent.kind === 'reorder' && advisory && options.verifyRestoreSources) {
          const proof = await readOrderWinner(operation, advisory, measured);
          if (disposed) return;
          if (proof) {
            adoptCurrent(proof.current, readingOverLocalMoves);
            retainedSaves = proof.history.saves.map(reconcileSave); nextSave = proof.history.nextBefore;
            orderComparison = { head: proof.current.head, ready: proof.ready };
          }
        }
        const evidence = changesMembership(request.intent)
          ? sectionComparison?.ready ? 'Compare the orders and wording above.'
            : 'The section comparison is incomplete. Check again or go back.'
          : recovery.holdsEdits() ? 'Check the unconfirmed section change before making another edit.'
          : orderComparison && nextSave ? 'Use Review CV saves, then More CV saves. Check this order again.'
          : orderComparison?.ready ? 'Compare both orders. You can keep revision ' + winner.ordinal + '.'
          : (renew || orderComparison) && advisory?.evidence === 'current'
          ? 'Section changes are on hold. Check this order again or go back.'
          : advisory?.evidence === 'current'
          ? draftAllows(reapplyIntent(operation.request), advisory.head!, operation.request.order)
            ? 'Source evidence is current. You can reapply your order.' : 'The included sections changed. The original edit cannot be reapplied as shown.'
          : advisory?.evidence === 'stale_evidence' ? 'Source evidence changed. Review the source before reapplying.'
          : 'Current evidence is unavailable. Check this save again.';
        message = changesMembership(request.intent) ? 'Another save created revision ' + winner.ordinal + '. ' + evidence
          : `The saved order changed. ${orderComparison?.ready ? '' : 'Compare both orders. '}${evidence}`;
      }
      else if (!maySubmit(operation)) message = changesMembership(request.intent)
        ? 'This section save is unconfirmed. Refresh the saved CV draft or check again.'
        : 'This save is pending. Check the unconfirmed section change first.';
      else if (advisory?.head && advisory.evidence === 'current') message = 'This save is pending. You can continue it.';
      else if (advisory?.evidence === 'stale_evidence') message = `This save is pending. Source evidence changed. ${retainedWords(request)}`;
      else message = `This save is pending. Current evidence is unavailable. ${retainedWords(request)}`;
    } else {
      const unobserved = checked?.observation === 'unobserved';
      const later = !result.ok && isLaterVersion(result.reason);
      const found = later ? laterVersionWords
        : unobserved ? 'No record was found for this exact save.' : 'This save could not be read.';
      if (releasePassedChange(operation)) message = `${found} ${passedWords}`;
      else if (later) message = laterVersionWords;
      else if (unobserved && changesMembership(request.intent)) message = await noAdmission(operation);
      else message = `${found} ${retainedWords(request)} Check again.`;
    }
    await finishSectionRead();
    if (disposed) return;
    if (orderComparison?.ready && pending === operation) renew?.();
    busy = false;
    reportOrder(message, { outcome }, () => {
      // Even the first unreadable response belongs to the exact original
      // Check. There may be no advisory or previously recorded choice.
      if (request.intent.kind === 'reorder' && outcome === 'save_unconfirmed') orderDecisionDestination = 'order-check';
      renderOrderResult(origin === 'order-check' || !conflict() ? 'order-check' : 'comparison', origin, request, reapplyingOrder, !!source);
    }, publish);
  }

  async function continueSave() {
    if (!pending?.digest || !maySubmit(pending) || busy || advisory?.evidence !== 'current' || !advisory.head ||
        !exactOperation(advisory.head.operation, pending.request.parent)) return;
    const publish = feedback.begin();
    busy = true; orderProgress = say('Continuing this save…'); render();
    watchSectionSave('continue');
    await submit(pending.request, pending.digest, 'continue', publish);
  }

  const exactExport = (value: ExportReference | null, expected: ExportReference) =>
    !!value && sameValue(value.binding, expected.binding) && exactOperation(value.revision, expected.revision);

  function watchFileAction(key: 'present-file' | 'file-check', parked: ReturnType<typeof filePointer.beforeReveal>) {
    fileReader?.dispose();
    const action = host.querySelector<HTMLButtonElement>(`[data-cv-focus="${key}"]`);
    fileReader = watchCvFileReader(action, host, parked());
    return fileReader;
  }

  function waitForFileSelection(reader: ReturnType<typeof watchCvFileReader>, inPlace = false) {
    if (!mountedSection || reader !== fileReader) return;
    const localStatus = mountedSection.querySelector<HTMLElement>('#campaign-cv-file-recovery-status');
    const status = (!view.review.draft.sectionMembership && localStatus) || mountedSection.querySelector<HTMLElement>(
      '#campaign-cv-file-recovery-status, .campaign-cv-file > .feedback, :scope > .feedback') || undefined;
    const files = mountedSection.querySelector('.campaign-cv-file');
    const selection = reader.waitForRelease(status, () => {
      // A local result can appear alongside a selected Review label or
      // progress message. Its own cleanup keeps both original nodes alive.
      if (inPlace) return true;
      const range = selectedDraftRange();
      return !!range && !!retainDraftSelection() && !(status && range.intersectsNode(status)) && !(files && range.intersectsNode(files));
    });
    deferredFile = selection?.controller;
    return selection?.released;
  }

  function fileRefused(reason: string, saving = false) {
    if (isLaterVersion(reason)) return laterVersionWords;
    if (reason === 'stale_parent') return saving
      ? 'The saved CV changed before this file could be saved. Refresh the draft to review its current file.'
      : 'The saved CV changed. Refresh the draft to review its current file.';
    if (view.review.draft.sectionMembership && ['stale_evidence', 'review_unavailable', 'original_source_unavailable'].includes(reason)) {
      return 'Original source could not be verified. Refresh the saved draft or return to document preparation.';
    }
  }

  function acceptsFileReview(review: MaterialReview) {
    return (view.review.draft.sectionMembership
      ? validDraftView({ ...view, review }, binding.scope.context, options.reviewIsValid, binding)
      : options.reviewIsValid(review)) && exactOperation(review.operation, view.head.operation) &&
      review.contentDigest === view.review.contentDigest && sameValue(review.draft, view.review.draft);
  }

  async function presentFile() {
    if (editsHeld() || reviewingFile || fileReview || savedFile || dirty()) return;
    const parked = filePointer.beforeReveal();
    const input = exportReference();
    reviewingFile = true;
    fileProgress = say('Reviewing the retained CV file…');
    reviewMessageAtAction = true;
    render();
    const origin = watchFileAction('present-file', parked);
    const result = await service.presentFile(input);
    const inPlace = !!showFileReviewInPlace && result.ok && exactExport(result.value, input) &&
      (result.value.review?.state === 'save_pending' || result.value.review?.state === 'reviewed') &&
      acceptsFileReview(result.value.review);
    const release = !disposed && waitForFileSelection(origin, inPlace);
    if (release) await release;
    const preserve = release || !origin.waiting() ? 'reader' : undefined;
    origin.dispose();
    if (disposed || fileReader !== origin || !exactExport(input, exportReference())) return;
    fileReader = undefined;
    reviewingFile = false;
    // The local outcome is still useful when someone has moved on. A
    // separate announcement may have taken the region, even with the same text.
    const announce = !preserve && fileProgress?.current?.() !== false;
    const report = (text: string) => {
      record(text);
      quietFileResult = !announce;
      if (announce) options.announce?.(text);
    };
    const refused = !result.ok && fileRefused(result.reason);
    if (result.ok && exactExport(result.value, input) && acceptsFileReview(result.value.review)) {
      if (!acceptFileVersion(view.head, result.value.review.document)) {
        refreshRequired = true;
        report('The saved file could not be verified. Refresh the saved CV draft to review its file.');
        render('refresh', 'present-file', false, preserve);
        return;
      }
      fileReview = structuredClone(result.value.review);
      savedFile = fileReview.document;
      if (fileReview.state === 'save_pending' && view.review.draft.sectionMembership) {
        filePending = input;
        fileFeedback = unconfirmedFile;
        report(fileFeedback);
        render('file-check', 'present-file', false, preserve ?? 'reveal');
        return;
      }
      if (fileReview.state === 'save_pending') {
        retainedFilePending = structuredClone(input);
        retainedFileFeedback = 'Check the original file save.';
        if (showFileReviewInPlace) {
          const showResult = showFileReviewInPlace;
          showFileReviewInPlace = undefined;
          // The heading and its description are the one pending result.
          record(pendingFileMessage);
          showResult(!preserve);
        } else {
          report(pendingFileMessage);
          render('file-held', 'present-file', false, preserve);
        }
        return;
      }
      if (savedFile) record(savedFileMessage);
      else if (view.review.draft.sectionMembership) report('Reviewed the retained CV file for this revision.');
      else {
        // The visible revision names Save on arrival and on a deliberate return.
        // Retire only our own progress without competing with that name.
        record('');
        quietFileResult = true;
        if (preserve && fileReview.state === 'reviewed' && showFileReviewInPlace) {
          const showResult = showFileReviewInPlace;
          showFileReviewInPlace = undefined;
          showResult(false);
          return;
        }
      }
      render(savedFile ? 'file-saved' : view.review.draft.sectionMembership ? 'file-review' : 'save-file',
        'present-file', false, preserve);
    } else if (refused) {
      refreshRequired = true;
      report(refused);
      render('refresh', 'present-file', false, preserve);
    } else {
      report('This CV file could not be reviewed. Try again.');
      reviewMessageAtAction = true;
      render('present-file', 'present-file', false, preserve);
    }
  }

  function saveFile() {
    if (editsHeld() || dirty() || savedFile || fileReview?.state !== 'reviewed') return;
    filePending = exportReference();
    return settleFile(filePending, 'save');
  }

  function checkFile() {
    if (busy) return;
    if (filePending) return settleFile(filePending, 'check');
    if (retainedRead || !retainedFilePending || checkingRestoreSources || confirming || refreshRequired ||
        !currentHead(view.head) || !exactExport(retainedFilePending, exportReference())) return;
    return checkRetainedFile(retainedFilePending);
  }

  async function checkRetainedFile(input: ExportReference) {
    const owner = mountedSection;
    const control = owner?.querySelector<HTMLButtonElement>('[data-cv-focus="file-check"]');
    if (!owner || !control?.isConnected || owner.parentElement !== host) return;
    const parked = filePointer.beforeReveal();
    if (doc.activeElement !== control) control.focus({ preventScroll: true });
    if (disposed || !control.isConnected || mountedSection !== owner || owner.parentElement !== host ||
        !owner.contains(control) || !exactExport(retainedFilePending, input)) return;
    const read = watchCvFileReader(control, host, parked());
    retainedRead = read;
    const result = await service.checkFile(input);
    if (disposed || retainedRead !== read) return;
    const owned = read.waiting() && exactExport(input, exportReference()) &&
      exactExport(retainedFilePending, input) && currentHead(view.head);
    retireRetainedRead();
    // Keep the original question, focus and selected text connected after
    // interruption. The retained operation is still available for an explicit
    // new Check. Only a waiting reader gets a handoff to the receipt.
    if (!owned) return;

    const reply = result.ok ? result.value : null;
    const closedCheck = !!reply && typeof reply === 'object' && Object.keys(reply).length === 4 &&
      ['binding', 'revision', 'document', 'origin'].every(key => Object.hasOwn(reply, key));
    const exact = closedCheck && exactExport(reply, input);
    if (exact && reply?.origin?.kind === 'generated' && exactOperation(reply.origin.review, input.revision) &&
        reply.document && options.documentIsValid(reply.document, view.review) &&
        Object.keys(reply.origin).length === 2 && Object.keys(reply.document).length === 8 &&
        ['fileVersionId', 'filename', 'format', 'interpretation', 'byteLength', 'contentDigest', 'duplicateOf', 'parentVersionId']
          .every(key => Object.hasOwn(reply.document!, key)) && reply.document.duplicateOf !== undefined &&
        acceptFileVersion(view.head, reply.document, false)) {
      const receipt = structuredClone({ ...reply, document: reply.document, origin: reply.origin });
      if (options.receipts?.observe({ ...view.review, state: 'saved', document: receipt.document }, { receipt, view }) !== false) {
        acceptFileVersion(view.head, receipt.document);
        confirmedFile = receipt;
        savedFile = receipt.document;
        retainedFilePending = null;
        quietFileResult = true;
        render('file-saved', 'file-check');
        return;
      }
    }
    retainedFileFeedback = !result.ok && isLaterVersion(result.reason) ? laterVersionWords
      : exact && reply?.document === null && reply.origin === null
      ? 'No saved file was confirmed. You can check it again.'
      : 'This file save could not be checked. You can check it again.';
    quietFileResult = true;
    render(undefined, undefined, false, 'reveal');
  }

  async function settleFile(input: ExportReference, action: 'save' | 'check') {
    // An older page may already have contributed recovery evidence. Keep it,
    // and leave the cursor in place for a fresh deliberate More CV saves.
    if (!view.review.draft.sectionMembership) retirePage();
    busy = true;
    const parked = filePointer.beforeReveal();
    fileProgress = sayFile(action === 'save' ? 'Saving the CV file…' : 'Checking this CV file save…');
    const from = action === 'save' ? 'save-file' : 'file-check';
    if (!updatePlainFile?.(input, 'working', from, true)) render('file-check', from, false, 'reveal');
    const origin = watchFileAction('file-check', parked);
    const result = action === 'save' ? await service.saveFile(input) : await service.checkFile(input);
    const release = !disposed && waitForFileSelection(origin);
    if (release) await release;
    const preserve = release || !origin.waiting() ? 'reader' : undefined;
    origin.dispose();
    if (disposed || fileReader !== origin) return;
    fileReader = undefined;
    busy = false;
    if (!host.isConnected || mountedSection?.parentElement !== host || wordingEditor) {
      fileProgress?.retire?.(); fileProgress = undefined;
      return;
    }
    const current = exportReference();
    if (!exactExport(filePending, input) || !exactExport(input, current)) {
      if (!exactExport(filePending, current)) filePending = null;
      fileReview = null;
      refreshRequired = true;
      const changed = 'The saved CV changed. Refresh the draft to review its current file.';
      if (filePending) sayFile(changed); else say(changed);
      render(filePending ? 'file-check' : 'refresh', 'file-check', false, preserve);
      return;
    }
    const refused = action === 'save' && !result.ok && fileRefused(result.reason, true);
    let confirmed: ExportReceipt | null = null;
    let recorded: SavedDocument | undefined;
    if (result.ok && (action === 'check' || !dirty()) && currentHead(view.head) && exactExport(result.value, input) && result.value.origin?.kind === 'generated' &&
        exactOperation(result.value.origin.review, input.revision) && result.value.document &&
        options.documentIsValid(result.value.document, view.review)) {
      const { document } = result.value;
      const saved = { ...view.review, state: 'saved' as const, document };
      if (document.duplicateOf === undefined) {
        if (!knownFiles.has(view.head.operation.operationId) && acceptFileVersion(view.head, document, false)) {
          // Both document and generated origin were checked above. Compare
          // the original object before cloning can drop an unexpected field.
          const description = options.receipts?.recordedDraft(saved, { receipt: result.value as ExportReceipt, view });
          if (description) recorded = structuredClone(description);
        }
      } else if (acceptFileVersion(view.head, document, false)) {
        const candidate = structuredClone(result.value as ExportReceipt);
        if (options.receipts?.observe(saved, { receipt: candidate, view }) !== false) confirmed = candidate;
      }
    }
    if (confirmed) {
      acceptFileVersion(view.head, confirmed.document);
      confirmedFile = confirmed;
      recordedFileOnly = false;
      savedFile = confirmed.document; filePending = null; retainedFilePending = null; record(savedFileMessage);
      if (!updatePlainFile?.(input, 'saved', 'file-check', !preserve)) render('file-saved', 'file-check', false, preserve);
    } else if (recorded) {
      recordedFileOnly = true;
      savedFile = recorded;
      filePending = null;
      retainedFilePending = null;
      record('');
      quietFileResult = true;
      render('file-saved', 'file-check', false, preserve);
    } else if (refused) {
      filePending = null; fileReview = null; refreshRequired = true;
      say(refused);
      render('refresh', 'file-check', false, preserve);
    } else {
      const message = action === 'save' ? unconfirmedFile
        : !result.ok && isLaterVersion(result.reason) ? laterVersionWords
        : 'This file save is unconfirmed. You can check it again.';
      if (preserve || fileProgress?.current?.() === false) {
        fileFeedback = message;
        record(message);
        quietFileResult = true;
      } else {
        sayFile(message);
      }
      if (!updatePlainFile?.(input, 'unknown', 'file-check', false)) render(undefined, undefined, false, preserve ?? 'reveal');
    }
  }

  render('heading', undefined, options.focusOnMount !== false);
  return {
    confirmedFileReceipt() {
      return !disposed && exactExport(confirmedFile, exportReference()) ? structuredClone(confirmedFile) : null;
    },
    dispose() {
      ordinaryOrderCue = undefined;
      releaseKeys();
      feedback.retire();
      retireOrderProgress();
      retireRetainedRead();
      restoreSourceRead?.dispose(); restoreSourceRead = undefined;
      fileProgress?.retire?.(); fileProgress = undefined;
      drag?.dispose(); drag = undefined;
      removeFinishedCheck?.();
      contactNotices.dispose();
      pendingReviewCleanup?.abort();
      deferredRestore?.abort();
      deferredFile?.abort(); fileReader?.dispose(); fileReader = undefined; filePointer.dispose();
      if (disposed) return;
      retirePage(); saveRead?.dispose(); saveRead = undefined; saveReadRequest = undefined; laterWordingPosition = undefined;
      if (!pending || readingOverLocalMoves) {
        const existingOrder = options.workspace?.orderIntent(binding);
        if (dirty() || moves.length || priorOrders.length) options.workspace?.rememberOrder(binding, structuredClone({
          binding, root: view.root, parent: view.head.operation, order, moves,
          ...(priorOrders.length ? { priorOrders } : {}),
          ...(omission ? { omission } : {}), ...(restoration ? { restoredSection: restoration } : {}),
        }));
        else if (!existingOrder || sameLocalDraft(existingOrder, view)) options.workspace?.rememberOrder(binding, undefined);
      }
      disposed = true; releaseWordingLeave?.(); wordingEditor?.dispose();
      layoutVisit?.dispose(); layoutVisit = null;
    },
  };
}
