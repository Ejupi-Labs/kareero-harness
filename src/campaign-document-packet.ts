import { laterVersionWords } from './document-lines';
import { unreadableRecordWords, type ListedDocument, type SavedDocument } from './career-documents';
import { personalLetterNotice } from './personal-letter-delivery';
import { captureDocumentScroll } from './document-recovery-feedback';
import { packetRoles, PacketChoices, samePacketDocument } from './campaign-packet-choices';
import { focusWorkspaceControl } from './workspace-focus';
import { watchPacketReading } from './campaign-packet-reading';
import { gmailNotice, mountApplicationWays, packetPageLinks, type ApplicationWaysPanel, type WaysAdapter } from './application-ways';
import { exactSavedPacketValue, type SavedPacketCvReference, type SavedPacketCvService } from './native-saved-campaign-packet-cv';
import { mountSavedPacketCvReader, watchSavedPacketCvPress } from './saved-campaign-packet-cv';
import { savedPacketLettersPanel, type createNativeSavedPacketLetters } from './saved-campaign-packet-letters';
import { mountPacketFileDescriptions, type PacketFileDescriptionsPanel } from './packet-file-descriptions';
import type { ContactAccess } from './document-contact-notices';

export type PacketRole = 'cv' | 'cover_letter' | 'other';
export type PacketMember = { role: PacketRole; fileVersionId: string; filename: string; contentDigest: string };
export type PacketOperation = { packetVersionId: string; reviewDigest: string };
export type PacketSelection = { goalId: string; vacancyId: string; postingIndex: number | null; revision: string };
export type PacketContext = { campaignId?: string; pantaContextId?: string; assessmentId: string; selection: PacketSelection };
export type SavedMaterialLocation = {
  context: PacketContext;
  operation: { operationId: string; reviewDigest: string };
  kind: 'cv' | 'letter';
  document: SavedDocument;
};
type SourceIdentity = { authority: string; tenant: string; postingId: string };
type SourceVersion = SourceIdentity & { verificationId: string; responseSha256: string; contentSha256: string; textSha256: string };
export type PacketReceipt = {
  operation: PacketOperation;
  state: 'reviewed' | 'saved';
  binding: { campaignId?: string; pantaContextId?: string; assessmentId: string; selection: PacketSelection; members: PacketMember[];
    localPreparation?: 'edited_cv';
    eligibility: { goalId: string; assessmentId: string; vacancySourceIdentity: SourceIdentity; observationRevision: { identity: SourceIdentity; verificationId: string; responseSha256: string; contentSha256: string; textSha256: string }; selectedFacts: { id: string; revision: string }[] };
    source: { goalId: string; vacancyId: string; listingTitle: string; officialSource: SourceVersion } };
};
type Available<T> = { outcome: 'available'; value: T } | { outcome: 'unavailable'; later?: true };
export type CampaignPacketService = {
  documents(before: string | null): Promise<Available<{ documents: SavedDocument[]; nextBefore: string | null }>>;
  list(goalId: string, before: string | null): Promise<Available<{ packets: PacketReceipt[]; nextBefore: string | null }>>;
  review(context: PacketContext, members: PacketMember[]): Promise<Available<PacketReceipt>>;
  present(operation: PacketOperation): Promise<Available<PacketReceipt>>;
  save(operation: PacketOperation): Promise<Available<PacketReceipt>>;
  check(operation: PacketOperation): Promise<{ outcome: 'observed'; value: PacketReceipt } | { outcome: 'not_observed' | 'unavailable'; later?: true }>;
};
type Options = {
  context: PacketContext;
  service: CampaignPacketService;
  savedCv?: SavedPacketCvService;
  savedLetters?: ReturnType<typeof createNativeSavedPacketLetters>;
  /** What Kareero says about the files of a packet. */
  files?: (operation: PacketOperation) => Promise<unknown>;
  contactDetails?: ContactAccess;
  /** The ways to apply, where no other page follows to show them. */
  ways?: WaysAdapter;
  onBack: () => void;
  onPrepareMaterial?: (refuse: (message: string) => void, currentEntry: () => boolean) => void;
  onReviewEmail?: (packet: PacketReceipt) => void;
  onReviewDelivery?: (packet: PacketReceipt) => void;
  /** Open the import over this page. Call the argument when the person comes back. */
  onImportCv?: (returned: () => void) => void;
  announce?: (message: string) => void;
  deadlineMs?: number;
};
const uuid = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
export const validPacketScope = (value: {campaignId?: string; pantaContextId?: string}) =>
  (uuid(value.campaignId) && value.pantaContextId === undefined) || (uuid(value.pantaContextId) && value.campaignId === undefined);
const digest = (value: string) => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
const filename = (value: string) => typeof value === 'string' && !!value && new TextEncoder().encode(value).length <= 255 && !/[\u0000-\u001f\\/:]/u.test(value);
const sameOperation = (a: PacketOperation, b: PacketOperation) => a.packetVersionId === b.packetVersionId && a.reviewDigest === b.reviewDigest;
const sameSelection = (a: PacketSelection, b: PacketSelection) => a.goalId === b.goalId && a.vacancyId === b.vacancyId && a.postingIndex === b.postingIndex && a.revision === b.revision;
const sameMembers = (a: PacketMember[], b: PacketMember[]) => a.length === b.length && a.every((m, i) => m.role === b[i].role && m.fileVersionId === b[i].fileVersionId && m.filename === b[i].filename && m.contentDigest === b[i].contentDigest);
function validMember(m: PacketMember) { return !!m && ['cv', 'cover_letter', 'other'].includes(m.role) && uuid(m.fileVersionId) && filename(m.filename) && digest(m.contentDigest); }
function safeIdentity(i: SourceIdentity) { return !!i && [i.authority, i.tenant, i.postingId].every(v => typeof v === 'string' && v.length > 0 && v.length <= 255 && !/[\u0000-\u001f]/u.test(v)); }
function sameIdentity(a: SourceIdentity, b: SourceIdentity) { return a.authority === b.authority && a.tenant === b.tenant && a.postingId === b.postingId; }
function sameBinding(a: PacketReceipt, b: PacketReceipt) {
  const x = a.binding, y = b.binding, p = x.source.officialSource, q = y.source.officialSource;
  return x.campaignId === y.campaignId && x.pantaContextId === y.pantaContextId && x.assessmentId === y.assessmentId &&
    x.localPreparation === y.localPreparation && sameSelection(x.selection, y.selection) && sameMembers(x.members, y.members)
    && x.source.goalId === y.source.goalId && x.source.vacancyId === y.source.vacancyId && x.source.listingTitle === y.source.listingTitle
    && sameIdentity(p, q) && p.verificationId === q.verificationId && p.responseSha256 === q.responseSha256 && p.contentSha256 === q.contentSha256 && p.textSha256 === q.textSha256
    && x.eligibility.goalId === y.eligibility.goalId && x.eligibility.assessmentId === y.eligibility.assessmentId
    && sameIdentity(x.eligibility.vacancySourceIdentity, y.eligibility.vacancySourceIdentity)
    && x.eligibility.selectedFacts.length === y.eligibility.selectedFacts.length && x.eligibility.selectedFacts.every((fact, i) => fact.id === y.eligibility.selectedFacts[i].id && fact.revision === y.eligibility.selectedFacts[i].revision);
}
function validReceipt(value: PacketReceipt, context: PacketContext): boolean {
  if (!value || !value.operation || !uuid(value.operation.packetVersionId) || !digest(value.operation.reviewDigest) || !['reviewed', 'saved'].includes(value.state)) return false;
  const b = value.binding;
  return !!b && validPacketScope(b) && validPacketScope(context) && b.campaignId === context.campaignId && b.pantaContextId === context.pantaContextId && b.assessmentId === context.assessmentId && !!b.selection && sameSelection(b.selection, context.selection)
    && !!b.eligibility && b.eligibility.goalId === context.selection.goalId && b.eligibility.assessmentId === context.assessmentId
    && safeIdentity(b.eligibility.vacancySourceIdentity) && !!b.eligibility.observationRevision && safeIdentity(b.eligibility.observationRevision.identity)
    && sameIdentity(b.eligibility.vacancySourceIdentity, b.eligibility.observationRevision.identity)
    && Array.isArray(b.eligibility.selectedFacts) && b.eligibility.selectedFacts.length <= 32 && b.eligibility.selectedFacts.every(f => !!f && uuid(f.id) && uuid(f.revision))
    && new Set(b.eligibility.selectedFacts.map(f => f.id)).size === b.eligibility.selectedFacts.length
    && !!b.source && b.source.goalId === context.selection.goalId && b.source.vacancyId === context.selection.vacancyId
    && typeof b.source.listingTitle === 'string' && b.source.listingTitle.length > 0 && b.source.listingTitle.length <= 2000
    && !!b.source.officialSource && safeIdentity(b.source.officialSource) && sameIdentity(b.source.officialSource, b.eligibility.vacancySourceIdentity)
    && uuid(b.source.officialSource.verificationId) && b.source.officialSource.verificationId === b.eligibility.observationRevision.verificationId
    && [b.source.officialSource.responseSha256, b.source.officialSource.contentSha256, b.source.officialSource.textSha256].every(digest)
    && b.source.officialSource.responseSha256 === b.eligibility.observationRevision.responseSha256
    && b.source.officialSource.contentSha256 === b.eligibility.observationRevision.contentSha256
    && b.source.officialSource.textSha256 === b.eligibility.observationRevision.textSha256
    && Array.isArray(b.members) && b.members.length > 0 && b.members.length <= 32 && b.members.every(validMember)
    && new Set(b.members.map(m => m.fileVersionId)).size === b.members.length
    && (!('localPreparation' in b) || (Object.hasOwn(b, 'localPreparation') && b.localPreparation === 'edited_cv'
      && !!b.campaignId && b.members.some(member => member.role === 'cv')));
}
export function validGoalReceipt(value: PacketReceipt, goalId: string): boolean {
  const b = value?.binding;
  if (!b || !validPacketScope(b) || !uuid(b.assessmentId) || !b.selection || b.selection.goalId !== goalId || typeof b.selection.vacancyId !== 'string' || !b.selection.vacancyId || b.selection.vacancyId.length > 200 || !digest(b.selection.revision) || !(b.selection.postingIndex === null || (typeof b.selection.postingIndex === 'number' && Number.isSafeInteger(b.selection.postingIndex) && b.selection.postingIndex >= 0))) return false;
  return validReceipt(value, { ...(b.campaignId ? {campaignId:b.campaignId} : {pantaContextId:b.pantaContextId}), assessmentId: b.assessmentId, selection: b.selection });
}
function validLibraryRecord(value: SavedDocument): boolean {
  if (!value) return false;
  const limit = value.format === 'history_json' ? 1024 * 1024 : ['text', 'markdown'].includes(value.format) ? 256 * 1024 : 16 * 1024 * 1024;
  return uuid(value.fileVersionId) && (value.parentVersionId === null ||
      (uuid(value.parentVersionId) && value.parentVersionId !== value.fileVersionId))
    && (value.duplicateOf == null || (uuid(value.duplicateOf) && value.duplicateOf !== value.fileVersionId))
    && filename(value.filename) && digest(value.contentDigest)
    && Number.isSafeInteger(value.byteLength) && value.byteLength > 0 && value.byteLength <= limit
    && (validDocument(value) || (['text', 'markdown'].includes(value.format) && ['narrative', 'fact_candidate'].includes(value.interpretation)) || (value.format === 'history_json' && value.interpretation === 'history'));
}
function validDocument(value: SavedDocument): boolean {
  return !!value && uuid(value.fileVersionId) && filename(value.filename) && digest(value.contentDigest)
    && ['pdf', 'docx'].includes(value.format) && value.interpretation === 'document'
    && Number.isSafeInteger(value.byteLength) && value.byteLength > 0 && value.byteLength <= 16 * 1024 * 1024;
}

let packetInstance = 0;

const locationMessages = {
  loading: 'Looking for this version…',
  more: 'This version is not on the pages shown yet. Load more documents to keep looking.',
  retry: 'The next page could not be checked. Choose Load more documents to try again.',
  unavailable: 'The list could not be checked. Refresh documents and reviews to try again.',
  conflict: 'The file details conflict. Refresh documents and reviews to check this version again.',
  missing: 'This version was not found. Refresh documents and reviews to check again.',
  locked: 'This version is here. Finish the pending packet action before changing your choice.',
  found: 'This is the saved version. You decide whether to include it.',
};

function matchesLocation(value: SavedMaterialLocation, context: PacketContext) {
  const { context: source, document, operation, kind } = value;
  return source && validPacketScope(source) && source.campaignId === context.campaignId &&
    source.pantaContextId === context.pantaContextId && source.assessmentId === context.assessmentId &&
    source.selection && sameSelection(source.selection, context.selection) &&
    operation && uuid(operation.operationId) && digest(operation.reviewDigest) && (kind === 'cv' || kind === 'letter') &&
    validLibraryRecord(document) && document.format === 'docx';
}

/** A persistent, scoped controller. Reads do not grant a save or an external action. */
export function createCampaignPacket(options: Options) {
  const context = structuredClone(options.context);
  const contextValid = !!context && validPacketScope(context) && uuid(context.assessmentId) && !!context.selection
    && uuid(context.selection.goalId) && typeof context.selection.vacancyId === 'string' && !!context.selection.vacancyId && context.selection.vacancyId.length <= 200
    && digest(context.selection.revision) && (context.selection.postingIndex === null || (typeof context.selection.postingIndex === 'number' && Number.isSafeInteger(context.selection.postingIndex) && context.selection.postingIndex >= 0));
  let host: HTMLElement | null = null, disposed = false, generation = 0, listGeneration = 0;
  let documents: SavedDocument[] = [], history: PacketReceipt[] = [];
  const prefix = 'campaign-packet-' + ++packetInstance + '-';
  const choices = new PacketChoices();
  let locator: { target: SavedMaterialLocation; result: keyof typeof locationMessages } | undefined;
  const confirmed = new Map<string, PacketReceipt>(), conflicting = new Set<string>();
  // The reader retains the complete saved receipt without changing the existing decision gates.
  const savedCvPackets = new Map<string, PacketReceipt>(), savedCvConflicts = new Set<string>();
  const loadFailures = new Map<string, string>();
  let controls = new WeakSet<Element>();
  let reading: ReturnType<typeof watchPacketReading> | undefined;
  let readerPress: ReturnType<typeof watchSavedPacketCvPress> | undefined;
  let cvReader: ReturnType<typeof mountSavedPacketCvReader> | undefined;
  let letterReader: ReturnType<typeof savedPacketLettersPanel> | undefined;
  let readerNotice = '';
  let retireEntryName: (() => void) | undefined;
  let awaitingRelease = false;
  let documentCursor: string | null = null, packetCursor: string | null = null;
  let documentSeen = new Set<string>(), packetSeen = new Set<string>();
  let loading = false, working = false, checking = false, review: PacketReceipt | null = null, status = '';
  let docsAvailable = false, historyAvailable = false;
  let pending: { kind: 'review'; members: PacketMember[] } | { kind: 'save'; receipt: PacketReceipt } | null = null;
  const say = (text: string, announce = true) => {
    status = text;
    if (announce && host && !disposed) options.announce?.(text);
  };
  const loadFailure = (key: string, text: string, announce: boolean) => {
    loadFailures.set(key, text);
    if (announce && host && !disposed) options.announce?.(text);
  };
  const scoped = (value: PacketReceipt) => validReceipt(value, context);
  const editable = () => !pending && !working && !checking && !loading;
  const live = (node: HTMLElement) => !disposed && controls.has(node) && node.isConnected && host?.contains(node) && !node.closest('[hidden], [inert]') &&
    (!awaitingRelease || node.dataset.packetFocus === 'back');

  function consistent(item: PacketReceipt) {
    const prior = confirmed.get(item.operation.packetVersionId);
    return (!prior || (sameOperation(prior.operation, item.operation) && sameBinding(prior, item)
      && (prior.state !== 'saved' || item.state === 'saved'))) && item.binding.members.every(member => choices.agrees(member));
  }
  function remember(item: PacketReceipt) {
    const id = item.operation.packetVersionId;
    choices.rememberMembers(item.binding.members);
    if (item.state === 'saved' && item.binding.campaignId === context.campaignId) {
      const original = savedCvPackets.get(id);
      if (!original) savedCvPackets.set(id, structuredClone(item));
      else if (!exactSavedPacketValue(item, original)) savedCvConflicts.add(id);
      else savedCvConflicts.delete(id);
    }
    confirmed.set(id, item); conflicting.delete(id);
    if (!pending && review?.operation.packetVersionId === id) review = item;
  }
  // A filtered or rejected page cannot confirm a new state. It can still
  // contradict a receipt we already know, including the one open for Save.
  function withholdChangedReceipts(items: PacketReceipt[]) {
    for (const item of items) {
      const id = item?.operation?.packetVersionId;
      const prior = confirmed.get(id), savedCv = savedCvPackets.get(id);
      if (savedCv && !exactSavedPacketValue(item, savedCv)) savedCvConflicts.add(id);
      if (prior && (!validGoalReceipt(item, context.selection.goalId) ||
        item.state !== prior.state || !sameOperation(prior.operation, item.operation) || !sameBinding(prior, item))) {
        conflicting.add(id);
      }
    }
  }
  function retain(items: PacketReceipt[]) {
    withholdChangedReceipts(items.filter(item => !belongs(item)));
    return items.filter(belongs).map(item => {
      const id = item.operation.packetVersionId;
      if (!consistent(item)) {
        conflicting.add(id);
        return confirmed.get(id) ?? item;
      }
      remember(item);
      return item;
    });
  }
  const held = (item: PacketReceipt) => conflicting.has(item.operation.packetVersionId) || !consistent(item);
  const canUse = (item: PacketReceipt) => editable() && item === review && scoped(item) && !held(item);
  const canPresent = (item: PacketReceipt) => !loading && historyAvailable && !working && !checking && !held(item) &&
    (!pending || (pending.kind === 'review' && sameMembers(item.binding.members, pending.members)));
  const button = (doc: Document, label: string, key: string, action: () => void, disabled = false) => {
    const node = doc.createElement('button'); node.type = 'button'; node.className = 'button button-secondary'; node.textContent = label; node.dataset.packetFocus = key;
    if (disabled) node.setAttribute('aria-disabled', 'true');
    node.onclick = () => { if (live(node) && !disabled && node.getAttribute('aria-disabled') !== 'true') action(); };
    return node;
  };
  function nameEntryResult(action: HTMLButtonElement, reason: HTMLParagraphElement) {
    // The first focus can read only the name. On deliberate return the
    // ordinary name and current description are read together.
    const doc = action.ownerDocument;
    const owner = new AbortController(), options = { signal: owner.signal };
    action.setAttribute('aria-label', action.textContent + '. ' + reason.textContent);
    function retire() {
      owner.abort();
      retireEntryName = undefined;
      action.removeAttribute('aria-label');
      if (reason.isConnected) action.setAttribute('aria-describedby', reason.id);
    }
    retireEntryName = retire;
    action.addEventListener('blur', retire, options);
    doc.defaultView?.addEventListener('blur', retire, options);
    doc.addEventListener('visibilitychange', () => { if (doc.hidden) retire(); }, options);
  }
  function canReadSavedCv(item: PacketReceipt) {
    const original = savedCvPackets.get(item.operation.packetVersionId);
    return !!options.savedCv && !!context.campaignId && item.state === 'saved' && item.binding.campaignId === context.campaignId &&
      !!original && exactSavedPacketValue(item, original) && !savedCvConflicts.has(item.operation.packetVersionId) &&
      validGoalReceipt(item, context.selection.goalId) && belongs(item) && !held(item) && !working && !checking && !loading && !pending;
  }
  function retireCvReader() {
    cvReader?.dispose(); cvReader = undefined;
  }
  function openSavedCv(item: PacketReceipt, memberIndex: number, slot: HTMLElement, opener: HTMLButtonElement,
    surface: HTMLElement) {
    const packetHost = host;
    if (!packetHost || surface.parentElement !== packetHost || !surface.contains(slot)) return;
    if (!review || !exactSavedPacketValue(review, item) || !canReadSavedCv(review) ||
        review.binding.members[memberIndex]?.role !== 'cv' || !live(opener)) return;
    if (cvReader?.opener === opener) { cvReader.startRead(); return; }
    retireCvReader(); readerNotice = '';
    const reference: SavedPacketCvReference = { packet: structuredClone(item), memberIndex,
      entry: { goalId: context.selection.goalId, campaignId: context.campaignId!, vacancyId: context.selection.vacancyId } };
    const current = () => !!review && exactSavedPacketValue(review, reference.packet) && canReadSavedCv(review) && !!live(opener);
    // Only the receipt can read its owner while the entire packet is suspended.
    // All packet actions, including retained callbacks, still require live().
    const receiptCurrent = (panel: HTMLElement): boolean => !disposed && !awaitingRelease &&
      host === packetHost && packetHost.isConnected && !packetHost.closest('[hidden], [inert], [aria-hidden=true]') &&
      surface.parentElement === packetHost && surface.contains(slot) && surface.hidden && surface.hasAttribute('inert') &&
      controls.has(opener) && opener.parentElement === slot && panel.parentElement === slot &&
      cvReader?.panel === panel && cvReader.opener === opener && cvReader.reference === reference &&
      context.selection.goalId === reference.entry.goalId && context.campaignId === reference.entry.campaignId &&
      context.selection.vacancyId === reference.entry.vacancyId && !!review && canReadSavedCv(review) &&
      exactSavedPacketValue(review, reference.packet) && review.binding.members[memberIndex]?.role === 'cv';
    const reader = mountSavedPacketCvReader({ slot, opener, reference, service: options.savedCv!, current, surface, receiptCurrent,
      checkpoint: retainsSelection => reading?.checkpoint(retainsSelection), continues: readerPress?.continues, deadlineMs: options.deadlineMs,
      onSuspend() {
        if (letterReader && surface.contains(letterReader.panel)) letterReader.retirePending();
      },
      onBack() {
        if (cvReader !== reader) return;
        const canReturn = current();
        retireCvReader();
        if (canReturn) reader.focusBack();
      },
    });
    cvReader = reader;
    reader.startRead();
  }

  // Only an accepted page can add evidence. An invalid page can still contradict
  // the receipt, even when the offending version was hidden by format filtering.
  function locateOnPage(raw: SavedDocument[] | undefined, accepted: boolean, append = false) {
    // Only a new refresh may clear conflicting evidence from an earlier page.
    if (!locator || (append && locator.result === 'conflict')) return;
    const file = locator.target.document;
    const matches = Array.isArray(raw) ? raw.filter(d => d?.fileVersionId === file.fileVersionId) : [];
    if (matches.length > 1 || matches.some(d => !samePacketDocument(file, d)) ||
        (append && !accepted && matches.length && documentSeen.has(file.fileVersionId))) {
      locator.result = 'conflict';
    } else if (!accepted) {
      locator.result = append && !documentSeen.has(file.fileVersionId) ? 'retry' : 'unavailable';
    } else if (choices.conflicting(file.fileVersionId)) {
      locator.result = 'conflict';
    } else if (documents.some(d => samePacketDocument(file, d))) {
      locator.result = 'found';
    } else {
      locator.result = documentCursor ? 'more' : 'missing';
    }
  }

  // Kept across redraws, and asked again on a refresh.
  const packetFiles = new Map<string, PacketFileDescriptionsPanel>();
  function filesOf(doc: Document, item: PacketReceipt) {
    const { operation } = item, read = options.files;
    let shown = packetFiles.get(operation.packetVersionId);
    if (!shown && read) {
      shown = mountPacketFileDescriptions(doc, { members: item.binding.members, contact: options.contactDetails,
        prepare: !!options.onPrepareMaterial,
        read: () => read(structuredClone(operation)) });
      packetFiles.set(operation.packetVersionId, shown);
    } else {
      // Nothing of an earlier drawing of the page stays on a control.
      shown?.draw();
    }
    return shown;
  }

  // Kept across redraws, so that a saved packet is asked about once.
  const waysToApply = new Map<string, ApplicationWaysPanel>();
  function applyGmail(button: HTMLButtonElement, shown: ApplicationWaysPanel) {
    const answer = shown.answer();
    if (answer && !gmailNotice(answer).usable) button.disabled = true;
    const reason = shown.element.querySelector('[data-gmail-reason]');
    if (reason) button.setAttribute('aria-describedby', reason.id);
  }
  function ways(doc: Document, saved: PacketReceipt) {
    const { packetVersionId } = saved.operation;
    let shown = waysToApply.get(packetVersionId);
    if (!shown && options.ways && host) {
      shown = mountApplicationWays(doc, {
        packet: { kind: 'documents', operation: saved.operation },
        adapter: options.ways,
        goalId: saved.binding.selection.goalId,
        links: packetPageLinks(host),
        onAnswer: () => {
          const button = host?.querySelector<HTMLButtonElement>('[data-packet-focus="review-gmail"]');
          const current = waysToApply.get(packetVersionId);
          if (button && current) applyGmail(button, current);
        },
      });
      waysToApply.set(packetVersionId, shown);
    }
    return shown;
  }

  function unreadableRecordHint(doc: Document, words: string) {
    const hint = doc.createElement('p'); hint.textContent = words; return hint;
  }
  function personalLetterHint(doc: Document) {
    const hint = doc.createElement('p'); hint.textContent = personalLetterNotice; return hint;
  }
  function render(focus?: string, force = false, passive = false, entryFailure?: string) {
    if (!host || disposed) return;
    awaitingRelease = reading?.defer(() => render(undefined, false, true)) ?? false;
    if (awaitingRelease) {
      host.querySelectorAll<HTMLElement>('[data-packet-focus]:is(input,select,button)').forEach(node => {
        if (node.dataset.packetFocus !== 'back') node.setAttribute('aria-disabled', 'true');
      });
      return;
    }
    const root = host, doc = root.ownerDocument;
    let previous = doc.activeElement instanceof HTMLElement && root.contains(doc.activeElement) ? doc.activeElement.dataset.packetFocus : undefined;
    if (cvReader) {
      const { reference, panel, opener } = cvReader;
      const samePacket = !!review && exactSavedPacketValue(review, reference.packet);
      if (panel.contains(doc.activeElement) && samePacket && !held(review!)) previous = opener.dataset.packetFocus;
      if (!samePacket || !canReadSavedCv(review!)) {
        const member = reference.packet.binding.members[reference.memberIndex];
        readerNotice = `The saved CV reader was closed. To read ${member.filename} · Version ${member.fileVersionId} again, open saved packet ${reference.packet.operation.packetVersionId}.`;
      }
      retireCvReader();
    }
    if (letterReader) {
      if (letterReader.panel.contains(doc.activeElement)) previous = 'find-saved-letters';
      letterReader.dispose(); letterReader = undefined;
    }
    const scroll = passive ? captureDocumentScroll(doc) : undefined;
    // A retired radio must not affect its replacement's native group if reinserted.
    root.querySelectorAll<HTMLInputElement>('.packet-file-roles input[type="radio"]').forEach(input => {
      input.removeAttribute('name');
      input.disabled = true;
    });
    root.replaceChildren();
    retireEntryName?.();
    const section = doc.createElement('section'); section.className = 'profile campaign-document-packet';
    const h = doc.createElement('h1'); h.tabIndex = -1; h.dataset.packetFocus = 'heading'; h.textContent = 'Prepare documents'; section.append(h);
    const intro = doc.createElement('p'); intro.className = 'intro'; intro.textContent = 'Choose saved documents for this opportunity. Preparing a packet does not share files or submit an application.'; section.append(intro);
    const back = button(doc, 'Back', 'back', options.onBack, working || checking); section.append(back);
    const prepare = options.onPrepareMaterial;
    let reason: HTMLParagraphElement | undefined;
    if (prepare) {
      const entry = button(doc, 'Prepare a document from confirmed facts', 'prepare-material', () => {
        if (reason) {
          entry.removeAttribute('aria-describedby');
          reason.remove();
          retireEntryName?.();
          reason = undefined;
        }
        const waiting = reading?.checkpoint();
        if (!waiting) return;
        const currentEntry = () => waiting() && !doc.hidden && !!live(entry) && editable() &&
          !entry.disabled && entry.getAttribute('aria-disabled') !== 'true';
        prepare(message => {
          if (!currentEntry()) return;
          // Focus reads the exact action and explanation together. A live
          // announcement here would request the same result a second time.
          render('prepare-material', true, false, message);
        }, currentEntry);
      }, !contextValid || !editable());
      section.append(entry);
      if (entryFailure) {
        reason = doc.createElement('p');
        reason.id = prefix + 'entry-reason';
        reason.className = 'feedback packet-entry-reason';
        reason.textContent = entryFailure;
        nameEntryResult(entry, reason);
        section.append(reason);
      }
    }
    if (status || readerNotice || loadFailures.size) {
      const feedback = doc.createElement('div'); feedback.className = 'feedback';
      for (const text of [status, readerNotice, ...loadFailures.values()]) {
        if (text) { const p = doc.createElement('p'); p.textContent = text; feedback.append(p); }
      }
      section.append(feedback);
    }
    if (pending?.kind === 'save' && !working) section.append(button(doc, 'Check this save', 'check', () => void check(), checking));
    if (pending?.kind === 'review' && !working) section.append(button(doc, 'Refresh saved reviews', 'refresh', () => void load(), loading));
    if (review) {
      const blocked = held(review);
      const card = doc.createElement('section'); const title = doc.createElement('h2'); title.tabIndex = -1; title.dataset.packetFocus = 'review'; title.textContent = review.state === 'saved' ? 'Saved packet' : 'Review your packet'; card.append(title);
      title.id = prefix + 'review-title';
      card.setAttribute('aria-labelledby', title.id);
      if (review.binding.localPreparation === 'edited_cv') {
        const scope = doc.createElement('p');
        scope.textContent = 'Local preparation only. This packet includes a CV with changes to its wording or sections. You can save and read the packet here. Sending is unavailable.';
        card.append(scope);
      }
      const packetId = doc.createElement('p');
      packetId.textContent = 'Packet version ' + review.operation.packetVersionId; card.append(packetId);
      const source = doc.createElement('p'); source.textContent = `Opportunity: ${review.binding.source.listingTitle}`; card.append(source);
      const identity = review.binding.eligibility.vacancySourceIdentity; const reference = doc.createElement('p'); reference.textContent = `Verified source: ${identity.authority} · ${identity.tenant} · Posting reference: ${identity.postingId}`; card.append(reference);
      const reviewing = review.state === 'reviewed';
      const list = doc.createElement(reviewing ? 'div' : 'ul');
      if (reviewing) {
        list.className = 'packet-review-members';
        list.setAttribute('role', 'list');
      }
      const described = blocked ? undefined : filesOf(doc, review);
      for (const [index, member] of review.binding.members.entries()) {
        const item = doc.createElement(reviewing ? 'div' : 'li');
        const caption = `${member.filename} · ${member.role === 'cv' ? 'CV' : member.role === 'cover_letter' ? 'Cover letter' : 'Other document'} · Version ${member.fileVersionId} · ${member.contentDigest}`;
        if (reviewing) item.setAttribute('role', 'listitem');
        const text = doc.createElement('p');
        if (!reviewing) text.className = 'packet-saved-caption';
        text.textContent = caption;
        item.append(text);
        const personal = documents.some(d => (d as ListedDocument).personalLetter && d.fileVersionId === member.fileVersionId);
        if (personal) item.append(personalLetterHint(doc));
        if (options.savedCv && context.campaignId && review.state === 'saved' && review.binding.campaignId === context.campaignId && member.role === 'cv') {
          const saved = structuredClone(review);
          const slot = doc.createElement('div'); slot.className = 'packet-saved-cv';
          const opener = button(doc, 'Read saved CV', `read-cv-${member.fileVersionId}`, () => openSavedCv(saved, index, slot, opener, section), !canReadSavedCv(review));
          opener.setAttribute('aria-label', `Read saved CV · ${member.filename} · Version ${member.fileVersionId}`);
          opener.setAttribute('aria-expanded', 'false');
          slot.append(opener); item.append(slot);
        }
        if (described) item.append(described.file(index, personal));
        list.append(item);
      }
      card.append(list);
      if (described) card.append(described.summary);
      if (options.savedLetters && context.campaignId && review.state === 'saved' && scoped(review) &&
          review.binding.members.length === 1 && review.binding.members[0].role === 'cv' && canReadSavedCv(review)) {
        const reference: SavedPacketCvReference = { packet: structuredClone(review), memberIndex: 0,
          entry: { goalId: context.selection.goalId, campaignId: context.campaignId, vacancyId: context.selection.vacancyId } };
        const reader = savedPacketLettersPanel(doc, prefix + 'saved-letters', reference, options.savedLetters,
          (): boolean => letterReader === reader && !awaitingRelease && !!review && exactSavedPacketValue(review, reference.packet) &&
            scoped(review) && canReadSavedCv(review), () => reading?.checkpoint());
        reader.finder.dataset.packetFocus = 'find-saved-letters';
        letterReader = reader;
        card.append(reader.panel);
      }
      const note = doc.createElement('p');
      note.textContent = canReadSavedCv(review) && review.binding.members.some(member => member.role === 'cv')
        ? 'To see the original Word paragraphs, choose Read saved CV, then Compare saved text. This comparison does not verify claims or send files.'
        : 'This view identifies the exact files. It does not show their contents or verify their claims.';
      card.append(note);
      if (blocked) {
        const warning = doc.createElement('p');
        warning.textContent = 'This packet could not be verified. Refresh documents and reviews.';
        card.append(warning);
      } else if (review.state === 'reviewed') {
        card.append(button(doc, 'Save this packet', 'save', () => void save(), !canUse(review)));
      } else if (scoped(review) && !review.binding.localPreparation) {
        const saved = review;
        const next = options.onReviewDelivery ?? options.onReviewEmail;
        const continueReview = () => { if (canUse(saved) && !saved.binding.localPreparation) next?.(saved); };
        if (options.onReviewDelivery) {
          card.append(button(doc, 'Review application channels', 'review-delivery', continueReview, !canUse(saved)));
        } else if (options.onReviewEmail) {
          const email = button(doc, 'Use packet for Gmail review', 'review-gmail', continueReview, !canUse(saved));
          card.append(email);
          const shown = ways(doc, saved);
          if (shown) {
            applyGmail(email, shown);
            card.append(shown.element);
          }
        }
      }
      section.append(card);
    }
    const library = doc.createElement('section'); const lh = doc.createElement('h2'); lh.tabIndex = -1; lh.dataset.packetFocus = 'library'; lh.textContent = 'Saved documents';
    lh.id = prefix + 'library'; library.setAttribute('aria-labelledby', lh.id); library.append(lh);
    const more = documentCursor && docsAvailable
      ? button(doc, 'Load more documents', 'more-documents', () => void moreDocuments(), loading || working || checking)
      : null;
    let located: HTMLInputElement | undefined;
    let destination: HTMLElement = lh;
    let notice: HTMLElement | undefined;
    if (locator) {
      const { target, result } = locator;
      const { fileVersionId, filename } = target.document;
      const state = result === 'found' && !editable() ? loading ? 'loading' : 'locked' : result;
      notice = doc.createElement('div');
      notice.className = 'packet-file-location';
      const identity = doc.createElement('p');
      identity.id = prefix + 'located-file';
      identity.textContent = filename + ' · Version ' + fileVersionId;
      const message = doc.createElement('p');
      message.textContent = locationMessages[state];
      message.id = prefix + 'location';
      const stop = button(doc, 'Stop looking', 'stop-looking', () => {
        locator = undefined;
        render('library', true);
      });
      notice.append(identity, message);
      destination = stop;
      if ((state === 'more' || state === 'retry') && more) {
        notice.append(more);
        destination = more;
      } else if (state === 'found') {
        const go = button(doc, 'Go to this file', 'go-to-file', () => {
          if (located && live(located) && !located.disabled && editable() && !reading?.isReading()) {
            focusWorkspaceControl(located, located.labels?.[0]);
          }
        });
        notice.append(go);
        destination = go;
      }
      destination.setAttribute('aria-describedby', identity.id + ' ' + message.id);
      notice.append(stop);
      library.append(notice);
    }
    if (loading) { const p = doc.createElement('p'); p.textContent = 'Loading saved documents and reviews…'; library.append(p); }
    else if (!docsAvailable) { const p = doc.createElement('p'); p.textContent = 'Saved documents could not be loaded.'; library.append(p); }
    else if (!documents.length) {
      const p = doc.createElement('p'); p.textContent = 'No saved PDF or Word documents were found.'; library.append(p);
      const offer = importButton(doc);
      if (offer) library.append(offer);
    }
    for (const choice of choices.held()) {
      const d = choice.document, id = d.fileVersionId;
      const row = doc.createElement('div'); row.className = 'packet-file packet-held';
      const original = doc.createElement('p');
      original.textContent = `${d.filename} · ${d.format.toUpperCase()} · Version ${id} · ${choice.role ? packetRoles[choice.role] : 'No role chosen'}`;
      const reason = doc.createElement('p'); reason.id = prefix + 'reason-' + id;
      reason.textContent = choices.conflicting(id)
        ? 'The file version does not match your original choice. Refresh documents and reviews or remove this choice.'
        : documentCursor && docsAvailable
          ? 'This choice has not been confirmed. Load more documents or remove this choice.'
          : 'This choice is unavailable. Refresh documents and reviews or remove this choice.';
      const remove = button(doc, 'Remove this choice', 'remove-' + id, () => {
        if (!editable()) return;
        choices.clear(id); review = null; status = ''; render('library');
      }, !editable());
      remove.setAttribute('aria-label', `Remove this choice · ${d.filename} · Version ${id}`);
      remove.setAttribute('aria-describedby', reason.id);
      row.append(original, reason, remove); library.append(row);
    }
    for (const d of documents) {
      const id = d.fileVersionId, selected = choices.checked(id), conflict = choices.conflicting(id);
      if (conflict && selected) continue;
      const row = doc.createElement('div'); row.className = 'packet-file';
      row.setAttribute('role', 'group');
      const choice = doc.createElement('div'); choice.className = 'packet-file-choice';
      const name = doc.createElement('label'); name.id = prefix + 'file-' + id;
      const caption = `${d.filename} · ${d.format.toUpperCase()}\nVersion ${id}`;
      name.textContent = caption;
      const check = doc.createElement('input'); check.type = 'checkbox'; check.dataset.packetFocus = 'doc-' + id;
      name.htmlFor = check.id = prefix + 'choice-' + id;
      function connectLabel(label: HTMLLabelElement, input: HTMLInputElement) {
        const readingLabel = () => {
          const selection = doc.getSelection();
          return !!selection && !selection.isCollapsed && Array.from({ length: selection.rangeCount },
            (_, index) => selection.getRangeAt(index)).some(range => range.intersectsNode(label));
        };
        let selectedOnRelease = false;
        label.onpointerdown = () => { selectedOnRelease = false; };
        label.onpointerup = () => { selectedOnRelease = readingLabel(); };
        label.onpointercancel = () => { selectedOnRelease = false; };
        label.onclick = event => {
          const selectedByPointer = event.detail > 0 && selectedOnRelease;
          selectedOnRelease = false;
          if (!live(input) || input.disabled || !editable() || selectedByPointer || readingLabel()) {
            event.preventDefault();
            return;
          }
          input.focus({ preventScroll: true });
          if (!live(input)) event.preventDefault();
        };
      }
      connectLabel(name, check);
      check.checked = !!selected; check.disabled = !editable() || !docsAvailable || conflict;
      if (locator?.result === 'found' && !check.disabled && samePacketDocument(locator.target.document, d)) {
        located = check;
        row.classList.add('packet-located-file');
        check.setAttribute('aria-describedby', prefix + 'location');
      }
      check.onclick = event => {
        if (!live(check) || check.disabled || !editable()) event.preventDefault();
      };
      check.onchange = () => {
        if (!live(check) || check.disabled || !editable()) return;
        if (check.checked) choices.choose(id); else choices.clear(id);
        review = null; status = ''; render();
      };
      choice.append(check, name); row.append(choice);
      if ((d as ListedDocument).personalLetter) row.append(personalLetterHint(doc));
      const unread = unreadableRecordWords(d as ListedDocument);
      if (unread) row.append(unreadableRecordHint(doc, unread));
      if (conflict) {
        const warning = doc.createElement('p'); warning.id = prefix + 'warning-' + id;
        warning.textContent = 'Conflicting file details. Refresh documents and reviews.';
        check.setAttribute('aria-describedby', warning.id);
        row.append(warning);
      } else if (selected) {
        const roles = doc.createElement('fieldset');
        roles.className = 'packet-file-roles';
        const legend = doc.createElement('legend');
        legend.id = prefix + 'use-' + id;
        roles.setAttribute('aria-labelledby', legend.id);
        legend.textContent = 'Use as';
        const suffix = doc.createElement('span'); suffix.className = 'visually-hidden';
        suffix.textContent = ' ' + caption;
        legend.append(suffix);
        roles.setAttribute('aria-describedby', name.id);
        const prompt = doc.createElement('p'); prompt.textContent = 'Choose a role';
        roles.append(legend, prompt);
        const focusRole = (value: string) => 'role-' + id + '-' + value;
        const assign = (value: string, focus: string) => {
          choices.setRole(id, value); review = null; status = ''; render(focus, true);
        };
        for (const [value, text] of Object.entries(packetRoles)) {
          const option = doc.createElement('div'); option.className = 'packet-file-role';
          const input = doc.createElement('input'); input.type = 'radio'; input.value = value;
          input.name = prefix + 'roles-' + id;
          input.id = prefix + focusRole(value);
          input.dataset.packetFocus = focusRole(value);
          input.disabled = check.disabled; input.required = true;
          input.checked = value === selected.role;
          input.onclick = event => {
            if (!live(input) || input.disabled || !editable()) event.preventDefault();
          };
          input.onchange = () => {
            if (live(input) && !input.disabled && editable() && input.checked) assign(value, focusRole(value));
          };
          const label = doc.createElement('label'); label.textContent = text; label.htmlFor = input.id;
          connectLabel(label, input);
          option.append(input, label);
          roles.append(option);
        }
        if (selected.role) {
          const clear = button(doc, 'Clear role', 'clear-role-' + id, () => {
            if (editable()) assign('', focusRole('cv'));
          }, check.disabled);
          clear.setAttribute('aria-label', 'Clear role · ' + name.textContent);
          roles.append(clear);
        }
        row.append(roles);
      }
      library.append(row);
    }
    if (more && !more.parentElement) library.append(more);
    // A listed file need not be a CV, so the import stays within reach after the list.
    const another = documents.length ? importButton(doc) : null;
    if (another) {
      another.classList.replace('button-secondary', 'button-quiet');
      library.append(another);
    }
    library.append(button(doc, 'Review selected documents', 'start', () => void start(), !choices.members() || !docsAvailable || !editable())); section.append(library);
    const prior = doc.createElement('section'); const ph = doc.createElement('h2'); ph.tabIndex = -1; ph.dataset.packetFocus = 'history'; ph.textContent = 'Saved reviews and packets'; prior.append(ph);
    if (!loading && !historyAvailable) { const p = doc.createElement('p'); p.textContent = 'Saved reviews could not be loaded.'; prior.append(p); }
    for (const item of history) {
      const row = doc.createElement('div'); row.className = 'packet-record';
      const id = item.operation.packetVersionId, active = scoped(item);
      const state = active ? item.state === 'saved' ? 'Saved' : 'Review'
        : item.state === 'saved' ? 'Earlier saved packet, review again before use' : 'Earlier review, needs a new review';
      const name = doc.createElement('p');
      name.textContent = state + (item.binding.localPreparation ? ' · Local preparation only' : '') + ' · Packet version ' + id;
      const members = doc.createElement('ul'); members.id = prefix + 'members-' + id;
      for (const member of item.binding.members) {
        const file = doc.createElement('li');
        file.textContent = `${packetRoles[member.role]} · ${member.filename} · Version ${member.fileVersionId}`;
        members.append(file);
      }
      row.append(name);
      if (held(item)) {
        const warning = doc.createElement('p');
        warning.textContent = 'Conflicting packet details. Refresh documents and reviews.';
        row.append(warning);
      } else if (active || item.state === 'saved') {
        const label = active ? 'Open review' : 'View saved packet';
        const open = button(doc, label, (active ? 'open-' : 'view-') + id,
          () => active ? void present(item) : showHistorical(item), !canPresent(item) || (!active && !!pending));
        open.setAttribute('aria-label', `${label} · ${name.textContent}`);
        open.setAttribute('aria-describedby', members.id);
        row.append(open);
      }
      row.append(members);
      prior.append(row);
    }
    if (packetCursor && historyAvailable) prior.append(button(doc, 'Load more reviews', 'more-reviews', () => void morePackets(), loading || working || checking));
    prior.append(button(doc, 'Refresh documents and reviews', 'refresh-all',
      () => void load(false, locator?.result !== 'found'), !contextValid || loading || working || checking));
    section.append(prior);
    controls = new WeakSet(section.querySelectorAll('button, input, select'));
    root.append(section);
    if (focus === 'locate' && locator && !passive) {
      if (located) focusWorkspaceControl(located, located.labels?.[0]);
      else focusWorkspaceControl(destination, notice);
      return;
    }
    const target = previous || force ? focus ?? previous : undefined;
    if (target) {
      const find = (key: string) => root.querySelector<HTMLElement>(`[data-packet-focus="${key}"]`);
      const fallback = target === 'import-cv' || target === 'more-documents' || target.startsWith('doc-') || target.startsWith('role-') || target.startsWith('clear-role-') || target.startsWith('remove-')
        ? 'library' : 'history';
      const control = find(target);
      if (control && reason) {
        const position = captureDocumentScroll(doc);
        control.focus({ preventScroll: true });
        if (doc.activeElement !== control || !position.unchanged()) return;
        const height = doc.documentElement.clientHeight || doc.defaultView?.innerHeight || 0;
        const rect = control.getBoundingClientRect();
        if (!height || !rect.height) return;
        // Leave the entire focus stroke visible. If the combined text is
        // too tall, start at the action so the rest follows in reading order.
        const first = Math.floor(rect.top - 6);
        const last = Math.ceil(reason.getBoundingClientRect().bottom - height);
        const delta = Math.min(first, Math.max(0, last));
        if (delta) (doc.scrollingElement ?? doc.documentElement).scrollTop += delta;
      } else {
        (control && !control.matches(':disabled') ? control : target.startsWith('read-cv-') ? find('refresh-all') : find(fallback))?.focus({ preventScroll: passive });
      }
    }
    scroll?.restore();
  }
  function beginPage(failure: string, focus: string, passive = false) {
    const epoch = ++listGeneration;
    loading = true;
    if (focus === 'refresh-all') for (const shown of packetFiles.values()) void shown.refresh();
    render(undefined, false, passive);
    const owns = reading?.checkpoint();
    const timeout = setTimeout(() => {
      if (disposed || epoch !== listGeneration) return;
      listGeneration++; loading = false;
      if (focus === 'refresh-all') {
        docsAvailable = historyAvailable = false;
        documents = []; choices.accept([]); history = [];
        loadFailures.clear();
      }
      const current = !passive && !!owns?.();
      if (focus !== 'more-reviews') locateOnPage(undefined, false, focus === 'more-documents');
      loadFailure(focus, failure, current);
      render(current ? focus : undefined, false, !current);
    }, options.deadlineMs ?? 10_000);
    return () => {
      clearTimeout(timeout);
      if (disposed || epoch !== listGeneration) return null;
      loading = false;
      return !passive && !!owns?.();
    };
  }
  function importButton(doc: Document) {
    const open = options.onImportCv;
    return open ? button(doc, 'Bring in a CV', 'import-cv', () => open(returnFromImport), working || checking) : null;
  }
  function returnFromImport() {
    if (disposed || !host) return;
    (host.querySelector<HTMLElement>('[data-packet-focus="import-cv"]') ??
      host.querySelector<HTMLElement>('[data-packet-focus="library"]'))?.focus({ preventScroll: true });
    void load(false, false, 'import-cv');
  }
  async function load(passive = false, seek = false, settled?: string) {
    if (!contextValid || disposed || !host) return;
    if (locator) locator.result = 'loading';
    const finish = beginPage('The refresh is unavailable. Try again.', 'refresh-all', passive);
    const epoch = listGeneration;
    // Either response can contradict a known identity before its sibling
    // returns. Only the complete, current read may publish a page or recover it.
    async function portion<T>(request: () => Promise<Available<T>>, compare: (value: T) => void) {
      try {
        const result = await request();
        if (epoch === listGeneration && result?.outcome === 'available') compare(result.value);
        return result;
      } catch { return null; }
    }
    const [docs, packets] = await Promise.all([
      portion(() => options.service.documents(null), page => {
        if (Array.isArray(page?.documents)) choices.reject(page.documents);
      }),
      portion(() => options.service.list(context.selection.goalId, null), page => {
        if (Array.isArray(page?.packets)) withholdChangedReceipts(page.packets);
      }),
    ]);
    const current = finish();
    if (current === null) return;
    loadFailures.clear();
    docsAvailable = docs?.outcome === 'available' && validDocumentPage(docs.value);
    if (docs?.outcome === 'available' && docsAvailable) {
      const raw = structuredClone(docs.value.documents);
      choices.accept(raw); documents = raw.filter(validDocument);
      documentCursor = docs.value.nextBefore;
      documentSeen = new Set(raw.map(d => d.fileVersionId));
    } else {
      documents = []; choices.accept([]);
      loadFailure('documents', 'Saved documents are unavailable. Refresh to try again.', current);
    }
    historyAvailable = packets?.outcome === 'available' && validPacketPage(packets.value);
    if (packets?.outcome === 'available' && historyAvailable) {
      history = retain(structuredClone(packets.value.packets));
      // The first packet can identify a member that was unknown when the
      // library replied. Compare again without accepting any rejected row.
      if (!docsAvailable && docs?.outcome === 'available' && Array.isArray(docs.value?.documents)) {
        choices.reject(docs.value.documents);
      }
      packetCursor = packets.value.nextBefore;
      packetSeen = new Set(packets.value.packets.map(p => p.operation.packetVersionId));
    } else {
      history = [];
      loadFailure('reviews', 'Saved reviews are unavailable. Refresh to try again.', current);
    }
    locateOnPage(docs?.outcome === 'available' ? docs.value?.documents : undefined, docsAvailable);
    render(current ? seek && locator ? 'locate' : settled : undefined, false, !current);
  }
  function belongs(p: PacketReceipt) { return p.binding.campaignId === context.campaignId && p.binding.pantaContextId === context.pantaContextId && p.binding.selection.vacancyId === context.selection.vacancyId; }
  function validDocumentPage(page: { documents: SavedDocument[]; nextBefore: string | null }) {
    return !!page && Array.isArray(page.documents) && page.documents.length <= 100 && page.documents.every(validLibraryRecord) && new Set(page.documents.map(d => d.fileVersionId)).size === page.documents.length
      && (page.nextBefore === null || (page.documents.length === 100 && page.nextBefore === page.documents[page.documents.length - 1].fileVersionId));
  }
  function validPacketPage(page: { packets: PacketReceipt[]; nextBefore: string | null }) {
    return !!page && Array.isArray(page.packets) && page.packets.length <= 50 && page.packets.every(p => validGoalReceipt(p, context.selection.goalId)) && new Set(page.packets.map(p => p.operation.packetVersionId)).size === page.packets.length
      && (page.nextBefore === null || (page.packets.length === 50 && page.nextBefore === page.packets[page.packets.length - 1].operation.packetVersionId));
  }
  async function moreDocuments() {
    const cursor = documentCursor;
    if (!cursor || !docsAvailable || loading || working || checking) return;
    const seeking = locator?.result === 'more' || locator?.result === 'retry';
    const failure = 'More documents could not be loaded. Try again.';
    const finish = beginPage(failure, 'more-documents');
    const result = await options.service.documents(cursor).catch(() => null);
    const current = finish();
    if (current === null) return;
    const page = result?.outcome === 'available' ? result.value : undefined;
    if (page && validDocumentPage(page) && page.documents.length && !page.documents.some(d => documentSeen.has(d.fileVersionId))) {
      loadFailures.delete('more-documents');
      const raw = structuredClone(page.documents);
      for (const doc of raw) documentSeen.add(doc.fileVersionId);
      choices.accept(raw, true); documents.push(...raw.filter(validDocument));
      documentCursor = page.nextBefore;
      locateOnPage(raw, true, true);
    } else {
      if (Array.isArray(page?.documents)) choices.reject(page.documents);
      locateOnPage(page?.documents, false, true);
      loadFailure('more-documents', failure, current);
    }
    const destination = seeking && locator ? 'locate' : documentCursor ? 'more-documents' : 'library';
    render(current ? destination : undefined, false, !current);
  }
  async function morePackets() {
    const cursor = packetCursor;
    if (!cursor || !historyAvailable || loading || working || checking) return;
    const failure = 'More reviews could not be loaded. Try again.';
    const finish = beginPage(failure, 'more-reviews');
    const result = await options.service.list(context.selection.goalId, cursor).catch(() => null);
    const current = finish();
    if (current === null) return;
    const page = result?.outcome === 'available' ? result.value : undefined;
    if (page && validPacketPage(page) && page.packets.length && !page.packets.some(p => packetSeen.has(p.operation.packetVersionId))) {
      loadFailures.delete('more-reviews');
      for (const item of page.packets) packetSeen.add(item.operation.packetVersionId);
      history.push(...retain(structuredClone(page.packets)));
      packetCursor = page.nextBefore;
    } else {
      if (Array.isArray(page?.packets)) withholdChangedReceipts(page.packets);
      loadFailure('more-reviews', failure, current);
    }
    render(current ? packetCursor ? 'more-reviews' : 'history' : undefined, false, !current);
  }
  function showHistorical(item: PacketReceipt) {
    if (pending || !canPresent(item) || item.state !== 'saved' || !validGoalReceipt(item, context.selection.goalId) || !belongs(item)) return;
    review = structuredClone(item);
    say('This earlier packet is saved. Review it again before using it for the current opportunity.');
    render('review');
  }

  function beginAction(message: string, timeoutMessage: string, recovery: string) {
    const epoch = ++generation;
    working = true;
    say(message); render();
    const owns = reading?.checkpoint();
    const timeout = setTimeout(() => {
      if (disposed || epoch !== generation) return;
      // An expired review must be recovered by deliberately opening its record.
      // An original Save can still confirm its own result.
      if (checking || recovery === 'refresh-all' || recovery === 'refresh') generation++;
      working = checking = false;
      const current = !!owns?.();
      say(timeoutMessage, current);
      render(current ? recovery : undefined, false, !current);
    }, options.deadlineMs ?? 10_000);
    return () => {
      clearTimeout(timeout);
      if (disposed || epoch !== generation) return null;
      working = checking = false;
      return !!owns?.();
    };
  }
  function finishReview(item: PacketReceipt, message: string, current: boolean) {
    pending = null; review = structuredClone(item); remember(review);
    const index = history.findIndex(row => sameOperation(row.operation, item.operation));
    if (index !== -1) history[index] = review;
    say(message, current); render(current ? 'review' : undefined, false, !current);
  }
  async function start() {
    const members = choices.members();
    if (!editable() || !docsAvailable || !members || !members.every(validMember)) return;
    const request = { kind: 'review' as const, members };
    pending = request; review = null;
    const failure = 'The review is not confirmed. Refresh saved reviews before continuing.';
    const finish = beginAction('Preparing the review…', failure, 'refresh');
    const result = await options.service.review(structuredClone(context), structuredClone(members)).catch(() => null);
    const current = finish();
    if (current === null || pending !== request) return;
    if (result?.outcome === 'available' && scoped(result.value) && sameMembers(result.value.binding.members, members) &&
        consistent(result.value)) {
      finishReview(result.value, result.value.state === 'saved' ? 'This packet is already saved.' : 'Review the exact files before saving.', current);
      void load(!current);
    } else {
      say(result?.outcome === 'unavailable' && result.later ? `${laterVersionWords} ${failure}` : failure, current);
      render(current ? 'refresh' : undefined, false, !current);
    }
  }
  async function present(item: PacketReceipt) {
    if (!canPresent(item) || !scoped(item)) return;
    const recovering = pending?.kind === 'review';
    const finish = beginAction('Opening the review…', 'This review is unavailable. Refresh saved reviews.', 'refresh-all');
    const result = await options.service.present(structuredClone(item.operation)).catch(() => null);
    const current = finish();
    if (current === null) return;
    if (result?.outcome === 'available' && scoped(result.value) && sameOperation(result.value.operation, item.operation) &&
        sameBinding(result.value, item) && consistent(result.value)) {
      const message = result.value.state === 'saved' ? 'This packet is saved.' : 'Review the exact files before saving.';
      finishReview(result.value, recovering ? 'Opened the selected record. The earlier request remains unconfirmed. ' + message : message, current);
    } else {
      conflicting.add(item.operation.packetVersionId);
      say(result?.outcome === 'unavailable' && result.later ? laterVersionWords
        : 'This review is unavailable or has changed. Refresh saved reviews.', current);
      render(current ? recovering ? 'refresh' : 'refresh-all' : undefined, false, !current);
    }
  }

  function savedResult(value: PacketReceipt | null, original: PacketReceipt, current: boolean, failure: string) {
    if (value && scoped(value) && value.state === 'saved' && sameOperation(value.operation, original.operation) &&
        sameBinding(value, original) && consistent(value)) {
      finishReview(value, 'Packet saved on this device. Nothing has been shared.', current);
      void load(!current);
    } else {
      say(failure, current); render(current ? 'check' : undefined, false, !current);
    }
  }
  async function save() {
    if (!review || review.state !== 'reviewed' || !canUse(review)) return;
    const request = { kind: 'save' as const, receipt: structuredClone(review) };
    pending = request;
    const failure = 'The save is not confirmed. Check this same save.';
    const finish = beginAction('Saving the packet…', failure, 'check');
    const result = await options.service.save(structuredClone(request.receipt.operation)).catch(() => null);
    const current = finish();
    if (current === null || pending !== request) return;
    savedResult(result?.outcome === 'available' ? result.value : null, request.receipt, current,
      result?.outcome === 'unavailable' && result.later ? `${laterVersionWords} ${failure}` : failure);
  }
  async function check() {
    if (pending?.kind !== 'save' || working || checking) return;
    const request = pending;
    checking = true;
    const finish = beginAction('Checking this save…', 'The check is unavailable. You can check the same save again.', 'check');
    const result = await options.service.check(structuredClone(request.receipt.operation)).catch(() => null);
    const current = finish();
    if (current === null || pending !== request) return;
    const unconfirmed = 'The save is not confirmed. A reviewed record does not show whether a save is still running.';
    savedResult(result?.outcome === 'observed' ? result.value : null, request.receipt, current,
      result?.outcome === 'unavailable' && result.later ? `${laterVersionWords} ${unconfirmed}` : unconfirmed);
  }
  function unmount() {
    generation++; listGeneration++;
    locator = undefined;
    retireCvReader(); readerNotice = '';
    letterReader?.dispose(); letterReader = undefined;
    reading?.dispose(); reading = undefined;
    readerPress?.dispose(); readerPress = undefined;
    if (working && pending) status = pending.kind === 'save' ? 'The save is not confirmed. Check this same save.'
      : 'The review is not confirmed. Refresh saved reviews before continuing.';
    working = checking = loading = awaitingRelease = false;
    host?.replaceChildren(); host = null;
    retireEntryName?.();
  }
  return {
    mount(target: HTMLElement, focus = 'heading', continuesEntry?: (event: KeyboardEvent) => boolean,
      location?: SavedMaterialLocation) {
      if (disposed) return;
      if (host) unmount();
      host = target;
      if (location && contextValid && matchesLocation(location, context)) {
        locator = { target: structuredClone(location), result: 'loading' };
        focus = 'library';
      }
      readerPress = watchSavedPacketCvPress(target);
      reading = watchPacketReading(target,
        event => {
          if (locator && event.repeat && event.key === 'Enter' && event.target instanceof HTMLElement &&
              target.contains(event.target) && event.target.closest('.packet-file-location')) {
            event.preventDefault();
            return true;
          }
          return !!continuesEntry?.(event) || !!readerPress?.continues(event);
        },
        event => !!cvReader?.repeatsRead(event));
      if (!contextValid) say('This opportunity is unavailable. Return to the campaign and review it again.');
      render(focus, true);
      if (contextValid) void load(false, !!locator);
    },
    unmount,
    dispose() {
      disposed = true; unmount();
      for (const shown of [...waysToApply.values(), ...packetFiles.values()]) shown.dispose();
    },
  };
}
