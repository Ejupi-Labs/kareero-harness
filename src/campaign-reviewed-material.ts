import { chooseNarrativePassage, type NarrativePassage } from './narrative-passage';
import type { GraphicalFileReference } from './campaign-cv-graphical-action';
import { personalLetterNotice } from './personal-letter-delivery';
import { appendLocalLetterBody, localDirectionExplanation, localDirectionSource, localLetterExpected, localLetterTexts, localLetterLanguage,
  localLetterRecovery, validLocalLetterProjection, type LocalLetterExpected, type LocalLetterIntent, type LocalLetterProjection,
  type LocalLetterRecovery } from './campaign-local-letter';
import { validMembershipMaterial, validMembershipShape, type SectionMembership } from './campaign-cv-section-membership';
import type { LetterFileService } from './campaign-letter-file';
import type { LetterRecovery } from './campaign-letter-recovery';
import type { EarlierLetterReader } from './earlier-letter-wording';
import { newGoalId } from './local-goals';
import { revealWorkspaceControl } from './workspace-focus';
import { validPacketScope, type PacketContext, type PacketReceipt, type SavedMaterialLocation } from './campaign-document-packet';
import { validSaved as validSavedDocument, type SavedDocument } from './career-documents';
import { validDocument, validGeneratedFileState } from './campaign-material-document';
import type { SavedCvReceipts } from './saved-cv-receipt';
import { revealSavedCvControl, savedCvReceiptControl, unconfirmedCvFile } from './saved-cv-receipt-view';
import { parseFact, type Fact } from './local-profile-facts';
import { bindingForReview, exactOperation, validDraftContext, validDraftView, type CvDraftService, type CvDraftWorkspace, type DraftView } from './campaign-cv-draft';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { mountCampaignLetterEditor } from './campaign-letter-editor';
import { validLetterRevision, type LetterRevision, type SaveLetterWording } from './campaign-letter-draft';
import type { OpenCareerProfile, AppStatusPublication } from './campaign-cv-wording-editor';
import { authoredParagraphs, type AuthoredWording } from './campaign-cv-wording';
import { captureDocumentScroll, documentRecoveryFeedback, focusDocumentRecovery, materialFocusFits, visibleMaterialFocus, watchDocumentRecoveryFocus } from './document-recovery-feedback';
import { observeReviewText } from './review-text-interaction';
import { createContactNotices, preparationTooLongWords, preparationUnreadableWords, type ContactAccess } from './document-contact-notices';
import { createLetterInputCheck, type CheckLetterInputs } from './campaign-letter-input-check';
import { samePublication, type PacketPublication } from './campaign-packet-row';
import { unreadableReviewWords, type UnreadableReview } from './unreadable-review';
import { mountWritingPreferences } from './writing-preferences';
import type { WritingPreferenceAccess } from './writing-preference-view-contract';
import { appendSignature, documentLines, isLaterVersion, laterVersionWords, validDraftContactDetails, type DocumentContactDetails } from './document-lines';

/** `later` says that only a newer version of Kareero reads what was asked for. */
type Available<T> = { outcome: 'available'; value: T } | { outcome: 'unavailable'; later?: true };
export type MaterialOperation = { operationId: string; reviewDigest: string };
export type MaterialRequest = PacketContext & { operationId?: string; kind: 'letter' | 'cv'; language: string; facts: { id: string; revision: string; wording: string }[]; narrative: { fileVersionId: string; contentDigest: string; excerpt: string } | null };
export type Paragraph = { text: string; provenance: { kind: 'opportunity' } | { kind: 'fact'; id: string; revision: string } | { kind: 'narrative'; fileVersionId: string; contentDigest: string } };
const unavailableFileReasons = {
  missing_bytes: 'The file bytes are missing.',
  length_mismatch: 'The file length does not match the recorded original.',
  digest_mismatch: 'The file digest does not match the recorded original.',
  unreadable_bytes: 'The file bytes could not be read.',
} as const;
type LetterFileCustody = { status: 'verified' | 'pending' | 'unconfirmed' }
  | { status: 'unavailable'; recordedFile: SavedDocument; reason: keyof typeof unavailableFileReasons };
export type MaterialReview = {
  operation: MaterialOperation;
  contentDigest: string;
  state: 'reviewed' | 'save_pending' | 'saved' | 'file_unavailable' | 'file_unconfirmed';
  document: SavedDocument | null;
  letterFileCustody?: LetterFileCustody;
  localLetter?: LocalLetterProjection;
  membershipRoot?: MaterialReview;
  draft: { request: MaterialRequest; eligibility: PacketReceipt['binding']['eligibility']; source: PacketReceipt['binding']['source']; facts: Fact[]; paragraphs: Paragraph[]; authoredWording?: AuthoredWording; sectionMembership?: SectionMembership; contactDetails?: DocumentContactDetails };
};
export type UnavailableSectionReview = Pick<MaterialReview, 'operation' | 'contentDigest'> & { root: MaterialOperation };
export type UnavailableLocalLetterReview = Pick<MaterialReview, 'operation' | 'contentDigest'> & { kind: 'local_letter' };
export type UnavailableReview = UnavailableSectionReview | UnavailableLocalLetterReview;
export type HistoryItem = { review: MaterialReview } | { unavailable: UnavailableReview } | { unreadable: UnreadableReview };
export type HistoryPage = Available<{ items: HistoryItem[]; nextBefore: string | null }>;
export type MaterialService = {
  facts(): Promise<Available<Fact[]>>;
  documents(before: string | null): Promise<Available<{ documents: SavedDocument[]; nextBefore: string | null }>>;
  narrative(fileVersionId: string, contentDigest: string, offset: number): Promise<Available<{ fileVersionId: string; contentDigest: string; offset: number; text: string; nextOffset: number | null }>>;
  list(goalId: string, before: string | null, operationId?: string): Promise<Available<{ reviews: MaterialReview[]; nextBefore: string | null }>>;
  catalogue?(goalId: string, before: string | null): Promise<HistoryPage>;
  review(request: MaterialRequest): Promise<Available<MaterialReview> | { outcome: ContactRefusal }>;
  checkLetterInputs?: CheckLetterInputs;
  checkLocalLetter?(request: MaterialRequest): Promise<Available<LocalLetterExpected> | { outcome: ContactRefusal }>;
  prepareLocalLetter?(request: MaterialRequest, intent: LocalLetterIntent): Promise<Available<MaterialReview> | { outcome: 'stale' | ContactRefusal }>;
  recoverLocalLetter?(request: MaterialRequest, intent: LocalLetterIntent): Promise<LocalLetterRecovery | { status: 'unavailable' }>;
  present(operation: MaterialOperation): Promise<Available<MaterialReview>>;
  save(operation: MaterialOperation): Promise<Available<{ operation: MaterialOperation; document: SavedDocument }> | { outcome: 'draft_owned' }>;
  check(operation: MaterialOperation): Promise<{ outcome: 'saved'; operation: MaterialOperation; document: SavedDocument } | { outcome: 'not_observed'; operation: MaterialOperation } | { outcome: 'unavailable'; later?: true }>;
};
/** Why a preparation wrote nothing: unreadable details, or a document too long with them. */
export type ContactRefusal = 'contact_unreadable' | 'too_long';
export type ActiveLetter = { status: 'editable' | 'held'; original: MaterialReview; draftRevision?: LetterRevision };
export type LetterDraftSave = (context: PacketContext, original: MaterialOperation, input: Parameters<SaveLetterWording>[0]) => ReturnType<SaveLetterWording>;
export type LetterRead = (context: PacketContext, original: MaterialOperation) => Promise<ActiveLetter | null>;
export type LetterHistoryAnchor = { original: MaterialOperation; file: SavedDocument | null; recordedFile?: SavedDocument };
type Options = WritingPreferenceAccess & { onLocateSavedFile?: (file: SavedMaterialLocation, current: () => boolean) => Promise<boolean>; cvDraftWorkspace?: CvDraftWorkspace; correctSource?: OpenCareerProfile; context: PacketContext; goalTitle?: string; publication?: PacketPublication; letterPublication?: PacketPublication; checkDraftEntry?: () => Promise<boolean>; service: MaterialService; contactDetails?: ContactAccess; cvDrafts?: CvDraftService; cvReceipts?: SavedCvReceipts; readLetter?: LetterRead; saveLetterDraft?: LetterDraftSave; letterFile?: (original: MaterialReview) => LetterFileService; letterRecovery?: (original: MaterialOperation) => LetterRecovery; earlierLetters?: (target: MaterialReview) => EarlierLetterReader; onLetterHistory?: (anchor: LetterHistoryAnchor) => void; onGraphicalHistory?: (file: GraphicalFileReference) => void; onBack: () => void; announce?: (text: string) => void; appStatus?: HTMLElement; appStatusPublication?: () => AppStatusPublication | undefined; deadlineMs?: number; makeId?: () => string };
const uuid = (value: string) => typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
const hash = (value: string) => typeof value === 'string' && /^[0-9a-f]{64}$/u.test(value);
const canonical = (value: unknown) => JSON.stringify(value, (_key, item: unknown) => item && typeof item === 'object' && !Array.isArray(item) ? Object.fromEntries(Object.entries(item).sort(([a], [b]) => a.localeCompare(b))) : item);
const same = (a: unknown, b: unknown) => canonical(a) === canonical(b);
const sameOperation = (a: MaterialOperation, b: MaterialOperation) => !!a && !!b && uuid(a.operationId) && a.operationId === b.operationId && hash(a.reviewDigest) && a.reviewDigest === b.reviewDigest;
const text = (value: unknown, max: number): value is string => typeof value === 'string' && value.trim().length > 0 && [...value].length <= max && !/[\u0000-\u0009\u000b-\u001f\u007f]/u.test(value);
const validLanguage = (value: string) => typeof value === 'string' && /^[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8}){0,3}$/u.test(value);
const narrativePageText = (value: unknown): value is string => typeof value === 'string' && [...value].length <= 2400 && !value.includes('\0');

type SourceReference = Partial<Pick<SavedDocument, 'format' | 'interpretation' | 'contentDigest' | 'byteLength'>>;
type SourceRecords = { seen: Set<string>; references: Map<string, SourceReference> };
function compatibleSource(first: SourceReference | undefined, second: SourceReference) {
  return !first || ((first.format === undefined || second.format === undefined ||
    (first.format === second.format && first.interpretation === second.interpretation)) &&
    (first.contentDigest === undefined || second.contentDigest === undefined ||
      (first.contentDigest === second.contentDigest && first.byteLength === second.byteLength)));
}

function preparationPage(page: { documents: SavedDocument[]; nextBefore: string | null }, prior?: SourceRecords) {
  if (!page || !Array.isArray(page.documents) || page.documents.length > 100 ||
      (page.nextBefore !== null && (!uuid(page.nextBefore) || page.documents.length !== 100 ||
        page.documents.at(-1)?.fileVersionId !== page.nextBefore))) return;
  // The library returns the newest version first. A referenced older file may
  // be off this page. Compare its role or bytes only when we have that evidence.
  const seen = new Set(prior?.seen), references = new Map(prior?.references);
  const expectOlder = (id: string, expected: SourceReference) => {
    const known = references.get(id);
    if (seen.has(id) || !compatibleSource(known, expected)) return false;
    references.set(id, { ...known, ...expected });
    return true;
  };
  const narratives: SavedDocument[] = [];
  for (const item of page.documents) {
    if (!item || typeof item.fileVersionId !== 'string' || typeof item.contentDigest !== 'string' ||
        (item.parentVersionId !== null && typeof item.parentVersionId !== 'string') ||
        (item.duplicateOf != null && typeof item.duplicateOf !== 'string') || !validSavedDocument(item) ||
        item.filename === '.' || item.filename === '..' || /[\p{Cc}\p{Cs}]/u.test(item.filename) ||
        new TextEncoder().encode(item.filename).length > 255) return;
    const { fileVersionId, format, interpretation, byteLength, contentDigest } = item;
    if (seen.has(fileVersionId) || !compatibleSource(references.get(fileVersionId), item)) return;
    seen.add(fileVersionId);
    references.delete(fileVersionId);
    if (item.parentVersionId && !expectOlder(item.parentVersionId, { format, interpretation })) return;
    if (item.duplicateOf && !expectOlder(item.duplicateOf, { byteLength, contentDigest })) return;
    if (interpretation === 'narrative') narratives.push(structuredClone(item));
  }
  return { records: { seen, references }, narratives, cursor: page.nextBefore };
}

function revealPreparationButton(button: HTMLButtonElement) {
  const doc = button.ownerDocument, height = doc.defaultView?.innerHeight;
  if (!height || !doc.hasFocus() || doc.activeElement !== button || !doc.getSelection()?.isCollapsed) return;
  const box = button.getBoundingClientRect();
  if (!box.height) return;
  const row = button.closest<HTMLElement>('.saved-cv-choice');
  if (row?.firstChild) {
    // Measure the actual filename and version. The separator and space above
    // them may be off screen even when the text and Open outline both fit.
    const range = doc.createRange();
    range.selectNodeContents(row.firstChild);
    const label = range.getBoundingClientRect?.() ?? row.getBoundingClientRect();
    const top = Math.floor(Math.min(label.top, box.top - 6));
    const bottom = Math.ceil(Math.max(label.bottom, box.bottom + 6) - height);
    if (label.height && bottom <= top) {
      if (top >= 0 && bottom <= 0) return;
      const margin = Math.min(9, Math.floor((top - bottom) / 2));
      const scroll = doc.scrollingElement ?? doc.documentElement;
      scroll.scrollTop += top < 0 ? top - margin : bottom + margin;
      return;
    }
  }
  if (!materialFocusFits(box, height)) revealSavedCvControl(button);
}

const excerptWait = 'Leave this field to see the requested text. Editing here keeps this excerpt.';
const contactRefusalWords = (refusal: ContactRefusal) =>
  refusal === 'too_long' ? preparationTooLongWords : preparationUnreadableWords;
const localTooLong = 'This letter is too long with your contact details, so nothing was prepared. Choose fewer or shorter facts or a shorter passage, or shorten your contact details in Career profile. Then check the local letter direction again.';

function revealPreparationField(field: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement, mayReplace = false) {
  const doc = field.ownerDocument, height = doc.defaultView?.innerHeight, label = field.labels?.[0];
  if (!height || !label || field.disabled || ('readOnly' in field && field.readOnly) || !doc.hasFocus() ||
      doc.activeElement !== field || !doc.getSelection()?.isCollapsed) return;
  const box = field.getBoundingClientRect(), caption = label.getBoundingClientRect();
  let top = box.top - 6, bottom = box.bottom + 6;
  // For a taller field leave the browser's own caret reveal in charge.
  if (!box.height || bottom - top > height) return;
  const groupTop = Math.min(top, caption.top), groupBottom = Math.max(bottom, caption.bottom);
  if (groupBottom - groupTop <= height) {
    top = groupTop; bottom = groupBottom;
    if (mayReplace && caption.width) {
      // Measure at the actual wrapping width, out of flow. Only a later
      // verified replacement may show the explanation below this label.
      const sample = doc.createElement('p');
      sample.setAttribute('aria-hidden', 'true');
      sample.style.cssText = `visibility:hidden;position:fixed;top:0;left:0;width:${caption.width}px`;
      sample.textContent = excerptWait;
      label.after(sample);
      const end = caption.bottom + sample.getBoundingClientRect().height;
      sample.remove();
      if (end - top <= height) bottom = Math.max(bottom, end);
    }
  }
  if (top >= 0 && bottom <= height) return;
  const root = doc.scrollingElement ?? doc.documentElement;
  const limit = root.clientHeight ? root.scrollHeight - root.clientHeight : Infinity;
  const delta = top < 0 ? Math.floor(top) : Math.ceil(bottom - height);
  root.scrollTop = Math.max(0, Math.min(limit, root.scrollTop + delta));
}

function bounded<T>(promise: Promise<T>, ms: number): Promise<T> { return new Promise((resolve, reject) => { const timer = setTimeout(() => reject(new Error('unavailable')), ms); promise.then(value => { clearTimeout(timer); resolve(value); }, error => { clearTimeout(timer); reject(error); }); }); }
function validFileProjection(value: MaterialReview, exactLetter: boolean) {
  const custody = value.letterFileCustody;
  if (custody === undefined) return validGeneratedFileState(value);
  if (!exactLetter || value.draft.request.kind !== 'letter' || !custody || typeof custody !== 'object') return false;
  if (custody.status === 'unavailable') {
    return Object.keys(custody).length === 3 && value.state === 'file_unavailable' && value.document === null &&
      typeof custody.reason === 'string' && Object.hasOwn(unavailableFileReasons, custody.reason) &&
      validDocument(custody.recordedFile, value) &&
      custody.recordedFile.duplicateOf === null;
  }
  if (Object.keys(custody).length !== 1) return false;
  if (custody.status === 'verified') return value.state === 'saved' && !!value.document && validDocument(value.document, value);
  if (custody.status === 'pending') return value.state === 'save_pending' && value.document === null;
  return custody.status === 'unconfirmed' && value.state === 'file_unconfirmed' && value.document === null;
}

function validReview(value: MaterialReview, context: PacketContext, facts: Fact[] | null, request?: MaterialRequest, exactLetter = false): boolean {
  return value?.draft?.sectionMembership === undefined && validProjection(value, context, facts, request, exactLetter);
}

const onlyFields = (value: object, allowed: string[]) => Object.keys(value).every(key => allowed.includes(key));
const suppliedStrings = (value: Record<string, unknown>, names: string[], nullable: string[] = []) =>
  names.every(key => !(key in value) || typeof value[key] === 'string') &&
  nullable.every(key => !(key in value) || value[key] === null || typeof value[key] === 'string');

// Earlier reads can omit descriptive fields. When present they belong to this exact selection.
function validEvidenceFields({ request, source, eligibility }: MaterialReview['draft']): boolean {
  const version = eligibility.observationRevision, identity = eligibility.vacancySourceIdentity, official = source.officialSource;
  if (!onlyFields(eligibility, ['goalId', 'assessmentId', 'vacancySourceIdentity', 'observationRevision', 'selectedFacts', 'interpretationId']) ||
      ('interpretationId' in eligibility && (request.pantaContextId !== undefined ||
        typeof eligibility.interpretationId !== 'string' || !uuid(eligibility.interpretationId))) ||
      !onlyFields(identity, ['authority', 'tenant', 'postingId']) ||
      !onlyFields(official, ['authority', 'tenant', 'postingId', 'verificationId', 'responseSha256', 'contentSha256', 'textSha256', 'identity']) ||
      ('identity' in official && !same(official.identity, identity)) ||
      !onlyFields(version, ['identity', 'verificationId', 'responseSha256', 'contentSha256', 'textSha256',
        'title', 'organization', 'location', 'sourceUrl', 'apiUrl', 'observedAt', 'transport']) ||
      !suppliedStrings(version, ['title', 'sourceUrl', 'apiUrl'], ['organization', 'location']) ||
      ('observedAt' in version && !Number.isSafeInteger(version.observedAt)) ||
      ('transport' in version && version.transport !== 'rendered_browser') ||
      ('postingIndex' in source && source.postingIndex !== request.selection.postingIndex) ||
      !suppliedStrings(source, ['goalTitle', 'listingId', 'provider', 'observedAt', 'referenceState'], ['lastCheckedAt', 'advertisedType'])) return false;
  // The official posting and a browser inbox observation are mutually exclusive origins.
  // Historical summaries can lack the full posting record and provider together.
  if ('browserObservation' in source || ('provider' in source && source.provider !== 'official_campaign') ||
      (('provider' in source || 'source' in source) && !('postingIndex' in source)) ||
      ('title' in version && source.listingTitle !== version.title)) return false;
  if (!('source' in source)) return true;
  if (source.source === null) return request.selection.postingIndex === null;
  const details = source.source;
  if (request.selection.postingIndex === null || typeof details !== 'object' || Array.isArray(details) || !('linkStatus' in details) ||
      !('availability' in details) || !suppliedStrings(details, ['linkStatus', 'availability'],
        ['postingId', 'sourceId', 'sourceName', 'sourceKind', 'sourceUrl', 'openKey', 'freshness',
          'observedOpenAt', 'verifiedOpenAt', 'lastSeenAt', 'publishedAt'])) return false;
  return (!('postingId' in details) || details.postingId === identity.postingId) &&
    (!('sourceId' in details) || details.sourceId === identity.tenant) &&
    (!('sourceName' in details) || details.sourceName === identity.authority) &&
    (!('sourceKind' in details) || details.sourceKind === 'official') &&
    (!('sourceUrl' in details) || !('sourceUrl' in version) || details.sourceUrl === version.sourceUrl) &&
    (!('active' in details) || details.active === null || typeof details.active === 'boolean') &&
    (!('sourceEnabled' in details) || details.sourceEnabled === null || typeof details.sourceEnabled === 'boolean');
}

function validProjection(value: MaterialReview, context: PacketContext, facts: Fact[] | null, request?: MaterialRequest, exactLetter = false): boolean {
  if (!value || !sameOperation(value.operation, value.operation) || !hash(value.contentDigest) || !value.draft || !value.draft.request
      || !Array.isArray(value.draft.paragraphs) || !validDraftContactDetails(value.draft)) return false;
  const draft = value.draft, input = draft.request, eligibility = draft.eligibility, source = draft.source;
  if ((input.operationId !== undefined && input.operationId !== value.operation.operationId) || !validPacketScope(input) || input.pantaContextId !== context.pantaContextId || input.campaignId !== context.campaignId || input.assessmentId !== context.assessmentId || !same(input.selection, context.selection) || (request && !same(input, request)) || !['letter', 'cv'].includes(input.kind) || !validLanguage(input.language) || !Array.isArray(input.facts) || input.facts.length > 32 || (!input.facts.length && !input.narrative)) return false;
  if (!onlyFields(input, ['operationId', 'campaignId', 'pantaContextId', 'assessmentId', 'selection', 'kind', 'language', 'facts', 'narrative']) ||
      !onlyFields(input.selection, ['goalId', 'vacancyId', 'postingIndex', 'revision']) ||
      input.facts.some(f => !f || Object.keys(f).length !== 3 || !uuid(f.id) || !uuid(f.revision) || !text(f.wording, 2000))) return false;
  if (!eligibility || eligibility.goalId !== context.selection.goalId || eligibility.assessmentId !== context.assessmentId || !source || source.goalId !== context.selection.goalId || source.vacancyId !== context.selection.vacancyId || !text(source.listingTitle, 2000) || !source.officialSource || !eligibility.vacancySourceIdentity || !eligibility.observationRevision) return false;
  const identity = eligibility.vacancySourceIdentity, version = eligibility.observationRevision, official = source.officialSource;
  if (![identity.authority, identity.tenant, identity.postingId].every(v => text(v, 255)) || !same(identity, version.identity) || identity.authority !== official.authority || identity.tenant !== official.tenant || identity.postingId !== official.postingId || !uuid(version.verificationId) || version.verificationId !== official.verificationId || ![version.responseSha256, version.contentSha256, version.textSha256].every(hash) || version.responseSha256 !== official.responseSha256 || version.contentSha256 !== official.contentSha256 || version.textSha256 !== official.textSha256) return false;
  if (!validEvidenceFields(draft) || !Array.isArray(eligibility.selectedFacts) || eligibility.selectedFacts.length > 32 ||
      eligibility.selectedFacts.some(f => !f || Object.keys(f).length !== 2 || !uuid(f.id) || !uuid(f.revision)) ||
      new Set(eligibility.selectedFacts.map(f => f.id)).size !== eligibility.selectedFacts.length) return false;
  if (!Array.isArray(draft.facts) || draft.facts.length !== input.facts.length || new Set(input.facts.map(f => f.id)).size !== input.facts.length) return false;
  const expected: Paragraph[] = [{ text: source.listingTitle, provenance: { kind: 'opportunity' } }];
  if (input.narrative !== null) {
    const n = input.narrative;
    if (!n || Object.keys(n).length !== 3 || !uuid(n.fileVersionId) || !hash(n.contentDigest) || !text(n.excerpt, 2400)) return false;
    for (const line of n.excerpt.split('\n').filter(line => line.trim())) expected.push({ text: line, provenance: { kind: 'narrative', fileVersionId: n.fileVersionId, contentDigest: n.contentDigest } });
  }
  for (let i = 0; i < input.facts.length; i++) {
    const selected = input.facts[i], fact = facts && (value.state === 'reviewed' || request) ? facts.find(item => item.id === selected.id && item.revision === selected.revision) : draft.facts[i];
    if (!fact || !parseFact(fact) || fact.id !== selected.id || fact.revision !== selected.revision || !same(fact, draft.facts[i]) || !text(selected.wording, 2000) || selected.wording !== fact.contribution) return false;
    for (const line of selected.wording.split('\n').filter(line => line.trim())) expected.push({ text: line, provenance: { kind: 'fact', id: fact.id, revision: fact.revision } });
  }
  // Only compare local occurrence structure here. The omitted text cannot prove the source.
  const hidden: Paragraph[] = [];
  const membership = draft.sectionMembership, overlay = draft.authoredWording;
  if (membership !== undefined) {
    if (!validMembershipShape(membership) || input.kind !== 'cv' || !validDraftContext(bindingForReview(value).context) ||
        input.operationId !== value.operation.operationId ||
        membership.root.operationId === input.operationId ||
        eligibility.selectedFacts.some(fact => membership.original.some(ref => ref.id === fact.id && ref.revision !== fact.revision)) ||
        !same(membership.included, input.facts.map(({ id, revision }) => ({ id, revision }))) ||
        (overlay && (overlay.draftId !== membership.draftId || !sameOperation(overlay.root, membership.root)))) return false;
    for (const block of membership.omitted) {
      if (block.capturedFrom.operationId === input.operationId ||
          block.effectiveParagraphs.length + hidden.length + expected.length > 64) return false;
      for (const line of block.effectiveParagraphs) {
        if (!text(line, 2000) || line.includes('\n')) return false;
        hidden.push({ text: line, provenance: { kind: 'fact', ...block.source } });
      }
    }
  }
  if (expected.length + hidden.length > 64) return false;
  const effective = authoredParagraphs(value, [...expected, ...hidden]);
  if (!effective || !same(effective, [...draft.paragraphs, ...hidden]) || (request && overlay !== undefined)) return false;
  if (Object.hasOwn(value, 'localLetter') && (overlay !== undefined || membership !== undefined ||
      !validLocalLetterProjection(value.localLetter, value))) return false;
  return validFileProjection(value, exactLetter);
}

// A complete catalogue record must pass these checks before its supplementary source read.
export function validHistoricalProjection(value: MaterialReview, goalId: string, exactLetter = false): boolean {
  const request = value?.draft?.request, selection = request?.selection;
  if (!request || !selection || !uuid(goalId) || selection.goalId !== goalId || !uuid(request.assessmentId)
      || !text(selection.vacancyId, 200) || !hash(selection.revision)
      || !(selection.postingIndex === null || (Number.isSafeInteger(selection.postingIndex) && selection.postingIndex >= 0))) return false;
  return validProjection(value, request, null, undefined, exactLetter);
}

export function validHistoricalMaterial(value: MaterialReview, goalId: string, exactLetter = false): boolean {
  return validHistoricalProjection(value, goalId, exactLetter) && (value.draft.sectionMembership === undefined ||
    validMembershipMaterial(value, value.membershipRoot, root => validReview(root, value.draft.request, null)));
}

export function sameMaterialReview(value: MaterialReview, expected: MaterialReview) {
  return sameOperation(value.operation, expected.operation) && value.contentDigest === expected.contentDigest &&
    same(value.draft, expected.draft) && same(value.localLetter, expected.localLetter);
}

export function confirmsMaterialFile(value: SavedDocument | null, expected: SavedDocument | null) {
  return !expected || !!value && value.fileVersionId === expected.fileVersionId &&
    value.byteLength === expected.byteLength && value.contentDigest === expected.contentDigest;
}

export function materialFileIdentity(file: SavedDocument) {
  return `${file.filename} · Version ${file.fileVersionId} · ${file.byteLength} bytes · SHA-256 ${file.contentDigest}`;
}

export function recordedLetterFile(value: MaterialReview) {
  return value.letterFileCustody?.status === 'unavailable' ? value.letterFileCustody.recordedFile : null;
}

export function agreesWithLetterFile(value: MaterialReview, expected: SavedDocument | null) {
  return value.letterFileCustody?.status === 'unconfirmed' ||
    confirmsMaterialFile(recordedLetterFile(value) ?? value.document, expected);
}

export function letterFileHold(value: MaterialReview, lastConfirmed: SavedDocument | null, previouslyRecorded: SavedDocument | null = null) {
  const custody = value.letterFileCustody;
  if (custody?.status === 'unavailable') {
    return `The recorded original file is unavailable. ${unavailableFileReasons[custody.reason]} Recorded original file: ${materialFileIdentity(custody.recordedFile)}.`;
  }
  if (custody?.status === 'unconfirmed') {
    const identity = lastConfirmed ? ` Last confirmed file: ${materialFileIdentity(lastConfirmed)}.`
      : previouslyRecorded ? ` Previously recorded file: ${materialFileIdentity(previouslyRecorded)}.` : '';
    return `The original saved file could not be confirmed.${identity}`;
  }
  return null;
}

export function appendMaterialText(area: HTMLElement, review: MaterialReview, narratives: SavedDocument[] = []): void {
  const doc = area.ownerDocument;
  const add = (tag: 'p' | 'small', value: string) => {
    const element = doc.createElement(tag);
    element.textContent = value;
    area.append(element);
  };
  const draft = review.draft, source = draft.source.officialSource;
  add('p', `${draft.source.listingTitle} · ${source.authority} / ${source.tenant} / ${source.postingId}`);
  add('p', `Document language: ${draft.request.language}. Selected text is not translated.`);
  add('p', `${draft.request.kind === 'letter' ? 'Cover letter.docx · Cover letter' : 'CV variant.docx · CV'} · ${review.contentDigest}`);
  if (review.localLetter) {
    add('p', draft.source.listingTitle);
    add('small', 'Verified opportunity');
    appendLocalLetterBody(area, review.localLetter);
    appendSignature(area, draft.contactDetails);
    add('p', 'Review ID: ' + review.operation.operationId);
    return;
  }
  for (const line of documentLines(draft)) {
    add('p', line.text);
    const origin = line.provenance;
    if (origin.kind === 'contact_details') {
      (area.lastElementChild as HTMLElement).dir = 'auto';
      add('small', 'Your contact details');
    } else if (origin.kind === 'fact') {
      const fact = draft.facts.find(item => item.id === origin.id && item.revision === origin.revision);
      add('small', `Confirmed fact · ${fact?.source ?? 'Source unavailable'} · Revision ${origin.revision}`);
    } else if (origin.kind === 'narrative') {
      const file = narratives.find(item => item.fileVersionId === origin.fileVersionId);
      add('small', `Selected narrative · ${file?.filename ?? 'Saved source'} · Version ${origin.fileVersionId}`);
    } else {
      add('small', 'Verified opportunity');
    }
  }
  add('p', `Review ID: ${review.operation.operationId}`);
}

let preparationSequence = 0;

export function createCampaignReviewedMaterial(options: Options) {
  const choicesId = `material-choices-${++preparationSequence}`;
  const context = structuredClone(options.context), service = options.service;
  const receipts = options.cvReceipts;
  const heldFiles = new Set<string>();
  let fileRefusal: { id: string; message: string } | undefined;
  let hasPreparation = false, preparationNotice = '';
  const contactNotices = createContactNotices({
    access: options.contactDetails,
    mark: (control, name) => { control.dataset.materialFocus = name; },
    active: () => !disposed && !!host,
  });
  /** Brings the words about the saved CV draft up to date where they stand. */
  let sayDraftAgain: (() => void) | undefined;
  let sourceRecords: SourceRecords | undefined;
  let host: HTMLElement | null = null, disposed = false, epoch = 0, busy = false, checking = false, loading = false, passiveReview = false, sourcesAvailable = false;
  let awaitingReview: MaterialRequest | null = null;
  let awaitingLocal: LocalLetterExpected | null = null;
  let localRetryAllowed = false;
  let presentingLocal = false;
  let localAttempt: { request: MaterialRequest; expected?: LocalLetterExpected; checking: boolean; message: string } | null = null;
  const localSources: ReturnType<typeof localDirectionSource>[] = [];
  let localPreviewSource: ReturnType<typeof localDirectionSource> | undefined;
  function clearLocalSources() {
    for (const reader of localSources.splice(0)) reader.dispose();
    localPreviewSource?.dispose();
    localPreviewSource = undefined;
  }
  function invalidateLocalChoice() { localAttempt = null; clearLocalSources(); }
  let facts: Fact[] = [], narratives: SavedDocument[] = [], reviews: MaterialReview[] = [], cursor: string | null = null, reviewCursor: string | null = null;
  let selected = new Map<string, { revision: string; wording: string }>(), narrative: MaterialRequest['narrative'] = null;
  let narrativePage = '', narrativeOffset = 0, narrativeNext: number | null = null;
  let selectedPassage: NarrativePassage | null = null, editedExcerpt = false;
  let kind: MaterialRequest['kind'] = 'letter', language = '', review: MaterialReview | null = null, pending: MaterialReview | null = null, message = '';
  let savedDraft: DraftView | null = null;
  // A file saved in the editor is a destination, never a catalogue row.
  let returnedFile: { operation: MaterialOperation; document: SavedDocument; notice: string; next?: string; checkingDraft?: boolean; draftFailure?: string } | undefined;
  let reviewMembership: 'member' | 'nonmember' | 'unavailable' = 'nonmember';
  let draftEditor: ReturnType<typeof mountCampaignCvDraft> | null = null;
  let letterEditor: ReturnType<typeof mountCampaignLetterEditor> | null = null;
  type WritingVisit = { root: HTMLElement; preparation: HTMLElement; opener: HTMLButtonElement; panel: HTMLElement;
    view?: ReturnType<typeof mountWritingPreferences>; position: ReturnType<typeof captureDocumentScroll>;
    fields: ReturnType<typeof writingFields>; selection?: readonly [Node, number, Node, number]; redraw: boolean };
  let writingVisit: WritingVisit | undefined;
  let writingVisitGeneration = 0;
  let letterTicket = 0, letterBusy = false;
  const knownLetterFiles = new Map<string, MaterialReview>();
  const heldLocalLetters = new Map<string, UnavailableLocalLetterReview>();
  const unreadableReviews = new Map<string, UnreadableReview>();
  const localReadRefusals = new Set<string>();
  const localReadFailure = 'The original local cover letter could not be verified for this applicant, and fresh authorization is needed.';
  const recordedLetterReviews = new Map<string, MaterialReview>();
  let letterFeedback: { operation: MaterialOperation; message: string; history: boolean; fileUnconfirmed: boolean } | null = null;
  let retainedSaveCheck: { operation: MaterialOperation; reading: boolean; message: string } | null = null;
  let retainedSaveDisplay: AbortController | undefined;
  let retainedPageSelection: { controller: AbortController; released: Promise<void> } | undefined;
  let textInteraction: ReturnType<typeof observeReviewText> | undefined;
  let sourceRead: { ticket: number; lifetime: AbortController; replacementView?: number; composing?: HTMLTextAreaElement;
    departure?: { control: HTMLButtonElement; position: ReturnType<typeof captureDocumentScroll> };
    compositionEnded?: HTMLTextAreaElement } | undefined;
  let sourceFeedback: { text: string; history: boolean } | undefined;
  let draftReadUnavailable = false, draftSourceUnverified = false, draftBusy = false, draftTicket = 0, viewIntent = 0;
  const expectedPublication = structuredClone(options.publication);
  const letterPublication = structuredClone(options.letterPublication);
  let inputCheck: (ReturnType<typeof createLetterInputCheck> & { renew(): void }) | undefined;
  function retireInputCheck() {
    inputCheck?.dispose();
    inputCheck = undefined;
  }
  const draftEntryFeedbackId = 'campaign-saved-cv-entry-feedback';
  const validCurrentReview = (value: MaterialReview, facts: Fact[] | null, input?: MaterialRequest, exactLetter = false) =>
    validReview(value, context, facts, input, exactLetter) &&
    (!expectedPublication || samePublication(value.draft.eligibility.observationRevision, expectedPublication));
  const validListedReview = (value: MaterialReview) => {
    if (receipts && value?.state === 'saved' && value.draft?.sectionMembership) {
      return validHistoricalMaterial(value, context.selection.goalId) &&
        same(bindingForReview(value).context, context) &&
        (!expectedPublication || samePublication(value.draft.eligibility.observationRevision, expectedPublication));
    }
    return validCurrentReview(value, options.readLetter && value?.draft?.request?.kind === 'letter' ? null : facts);
  };
  const fileHeld = (id: string) => heldFiles.has(id) || receipts?.held(id);
  const heldFile = (id: string) => unconfirmedCvFile(receipts?.last(id),
    receipts?.recorded(reviews.find(item => item.operation.operationId === id)));
  const operationKey = ({ operationId, reviewDigest }: MaterialOperation) => `${operationId}:${reviewDigest}`;
  const knownLetter = (item: MaterialReview) => knownLetterFiles.get(operationKey(item.operation)) ?? item;
  const earlierRecordedReview = (item: MaterialReview) => recordedLetterReviews.get(operationKey(item.operation));
  const earlierRecordedFile = (item: MaterialReview) => {
    const recorded = earlierRecordedReview(item);
    return recorded ? recordedLetterFile(recorded) : null;
  };
  const firstLetterFile = (item: MaterialReview) => knownLetterFiles.get(operationKey(item.operation))?.document ??
    earlierRecordedFile(item) ?? item.document;
  function unconfirmedLetterFile(item: MaterialReview): MaterialReview {
    if (!item.letterFileCustody && !earlierRecordedFile(item)) return item;
    return { ...item, state: 'file_unconfirmed', document: null, letterFileCustody: { status: 'unconfirmed' } };
  }
  function rememberLetter(item: MaterialReview) {
    if (!options.readLetter || item.draft.request.kind !== 'letter') return item;
    const key = operationKey(item.operation);
    if (item.document) {
      if (!knownLetterFiles.has(key) && confirmsMaterialFile(item.document, earlierRecordedFile(item))) {
        knownLetterFiles.set(key, structuredClone(item));
      }
    } else {
      const recorded = recordedLetterFile(item);
      if (recorded && !recordedLetterReviews.has(key)) recordedLetterReviews.set(key, structuredClone(item));
    }
    return knownLetter(item);
  }
  function localReadFeedback(control: HTMLButtonElement, operation: MaterialOperation, announce: boolean) {
    const row = control.parentElement;
    if (!row) return;
    const feedback = row.querySelector<HTMLElement>('[data-letter-open-feedback]') ?? control.ownerDocument.createElement('span');
    if (announce) feedback.setAttribute('role', 'status');
    else feedback.removeAttribute('role');
    if (!feedback.parentElement) {
      feedback.dataset.letterOpenFeedback = '';
      feedback.id = `cover-letter-open-status-${operation.operationId}`;
      control.setAttribute('aria-describedby', feedback.id);
      control.after(feedback);
    }
    feedback.textContent = `${localReadFailure} Choose Open to check the original review again.`;
  }
  function localUnconfirmed(input = awaitingReview) {
    return 'The local letter is not confirmed. Check this local letter again.' + (input?.operationId ? ` Review ${input.operationId}.` : '');
  }
  function withdrawLocalRetry() {
    if (!localRetryAllowed) return;
    localRetryAllowed = false;
    message = localUnconfirmed();
    const status = host?.querySelector<HTMLElement>('[data-material-message]');
    if (status) status.textContent = message;
    host?.querySelector('[data-material-focus="retry-local-letter"]')?.remove();
  }
  function retireLocalPreparation() {
    // The operation may already be durable. Keep its exact recovery request,
    // but never let a reply to the previous view restore personal content.
    withdrawLocalRetry();
    if ((awaitingLocal || pending?.localLetter || presentingLocal) && (busy || checking)) {
      epoch++;
      busy = false;
      checking = false;
      message = awaitingLocal
        ? localUnconfirmed()
        : 'The save is not confirmed. Check this same save.';
    }
    presentingLocal = false;
    clearLocalPreview();
  }
  function clearLocalPreview() {
    if (!review?.localLetter) return;
    review = null;
    passiveReview = true;
    letterFeedback = null;
    retainedSaveCheck = null;
    retainedSaveDisplay?.abort();
    localPreviewSource?.dispose();
    localPreviewSource = undefined;
    if (!pending && !awaitingReview) message = '';
  }
  function withholdLocalLetter(root: HTMLElement, item: MaterialReview, ownsFocus: boolean) {
    localReadRefusals.add(operationKey(item.operation));
    const doc = root.ownerDocument;
    const activeDocument = !writingVisit && !doc.hidden && doc.hasFocus();
    const current = review?.localLetter && sameOperation(review.operation, item.operation);
    const preview = current
      ? root.querySelector('[data-material-focus="review-heading"]')?.parentElement : null;
    const removedFocus = !!preview?.contains(doc.activeElement);
    if (current) {
      clearLocalPreview();
      preview?.remove();
      if (!message) root.querySelector('[data-material-message]')?.remove();
    }
    const control = root.querySelector<HTMLButtonElement>(`[data-material-focus="open-${item.operation.operationId}"]`);
    if (control) {
      localReadFeedback(control, item.operation, activeDocument);
      if (removedFocus && ownsFocus && activeDocument) control.focus({ preventScroll: true });
      return;
    }
    // A just-prepared letter may not yet be in the loaded history page. Its
    // original operation can be checked on the next explicit catalogue read.
    sourceFeedback = { text: `${localReadFailure} Choose Refresh saved drafts to check the original review again.`, history: true };
    if (writingVisit) { writingVisit.redraw = true; return; }
    const refresh = root.querySelector<HTMLButtonElement>('[data-material-focus="refresh"]');
    if (!refresh) return;
    const feedback = root.querySelector<HTMLElement>('[data-local-read-unavailable]') ?? doc.createElement('p');
    feedback.dataset.localReadUnavailable = '';
    feedback.id = `${choicesId}-local-read-unavailable`;
    feedback.className = 'feedback';
    if (activeDocument) feedback.setAttribute('role', 'status');
    feedback.textContent = sourceFeedback.text;
    refresh.setAttribute('aria-describedby', feedback.id);
    if (!feedback.isConnected) refresh.after(feedback);
    if (removedFocus && ownsFocus && activeDocument) refresh.focus({ preventScroll: true });
  }
  function showLetterHistory(item: MaterialReview) {
    const original = knownLetter(item);
    const recorded = earlierRecordedFile(item);
    const file = original.document && confirmsMaterialFile(original.document, recorded) ? original.document : null;
    options.onLetterHistory?.(structuredClone({
      original: original.operation, file, ...(!file && recorded ? { recordedFile: recorded } : {}),
    }));
  }
  const draftReviewIsValid = (value: MaterialReview) => validCurrentReview(value, null);
  const draftOwnsReview = (item: MaterialReview) => !!savedDraft &&
    (exactOperation(item.operation, savedDraft.root) || exactOperation(item.operation, savedDraft.head.operation));
  const say = (value: string) => { message = value; if (host && !disposed && !draftEditor && !writingVisit) options.announce?.(value); };
  const request = (): MaterialRequest => ({ ...structuredClone(context), kind, language, facts: facts.filter(f => selected.has(f.id)).map(f => ({ id: f.id, revision: f.revision, wording: selected.get(f.id)!.wording })), narrative: structuredClone(narrative) });
  const eligibleLocalRoute = () => !!context.campaignId && !context.pantaContextId &&
    !!options.writingPreferences && !!service.checkLocalLetter && !!service.prepareLocalLetter && !!service.recoverLocalLetter;
  const ready = () => sourcesAvailable && !loading && !busy && !checking && !pending && !awaitingReview && validLanguage(language) && (selected.size > 0 || !!narrative) && (!narrative || (text(narrative.excerpt, 2400) && narrativePage.includes(narrative.excerpt))) && [...selected].every(([id, choice]) => { const fact = facts.find(f => f.id === id); return !!fact && fact.revision === choice.revision && choice.wording === fact.contribution && text(choice.wording, 2000); });
  const localReady = () => eligibleLocalRoute() && kind === 'letter' && localLetterLanguage(language) &&
    selected.size > 0 && ready();
  function sameLocalChoice(input: MaterialRequest) {
    const { operationId: _operation, ...original } = input;
    return same(original, request());
  }
  function localChoice() {
    if (localAttempt && !sameLocalChoice(localAttempt.request)) invalidateLocalChoice();
    return localAttempt;
  }
  let preparationVersion = 0;
  function ownsPreparationControl(node: HTMLElement) {
    return !disposed && !draftEditor && !letterEditor && !writingVisit && node.isConnected && host?.contains(node) === true &&
      !node.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled');
  }

  /** Opens Career profile over this page, where the saved details can be replaced. */
  function contactProfileButton(doc: Document) {
    const open = options.contactDetails?.open;
    if (!open) {
      const hint = doc.createElement('p');
      hint.textContent = 'Open Career profile, then Name and contact details.';
      return hint;
    }
    return materialButton(doc, 'Open Career profile', 'contact-profile', () => open(said => {
      const control = host?.querySelector<HTMLElement>('[data-material-focus="contact-profile"]');
      host?.querySelector('[data-material-contact-returned]')?.remove();
      if (said) {
        const words = doc.createElement('p');
        words.className = 'supporting';
        words.dataset.materialContactReturned = '';
        words.textContent = said;
        control?.before(words);
      }
      control?.focus();
    }));
  }
  function materialButton(doc: Document, label: string, key: string, action: () => void, disabled = false,
    current?: () => boolean) {
    const version = preparationVersion;
    const node = doc.createElement('button');
    node.type = 'button'; node.className = 'button button-secondary'; node.textContent = label;
    node.dataset.materialFocus = key;
    if (disabled) node.setAttribute('aria-disabled', 'true');
    node.onclick = event => {
      if (key === 'locate-file' && event.defaultPrevented) return;
      if (!(current ? current() : version === preparationVersion) || !ownsPreparationControl(node)) return;
      if (key !== 'retry-local-letter') withdrawLocalRetry();
      if (key !== 'open-cv-draft' && key !== 'take-over-cv' && key !== 'edit-letter' && key !== 'writing-preferences') viewIntent++;
      action();
    };
    return node;
  }

  // Only an explicit save, check or exact original read may qualify a review.
  // Catalogue replacement and editor-only exports never inherit this identity.
  let confirmedOriginal: MaterialReview | null = null;
  function locationFor(item: MaterialReview): SavedMaterialLocation | null {
    const { document, operation, draft } = item;
    if (item !== confirmedOriginal || item.state !== 'saved' || !document ||
        !exactOperation(operation, operation) || !validDocument(document, item) ||
        document.duplicateOf === undefined || Object.keys(document).length !== 8 ||
        fileHeld(operation.operationId) || !same(context, options.context)) return null;
    const kind = draft.request.kind;
    if (kind === 'cv') {
      if (reviewMembership === 'unavailable' || !validListedReview(item) ||
          !receipts?.select(item, 'material_receipt')) return null;
    } else {
      const first = firstLetterFile(item);
      if (!validCurrentReview(item, null, undefined, true) ||
          (letterFeedback?.history && sameOperation(letterFeedback.operation, operation)) ||
          !same(document, first) || letterFileHold(item, first, earlierRecordedFile(item))) return null;
    }
    return structuredClone({ context, operation, kind, document });
  }

  function appendFileLocation(area: HTMLElement, item: MaterialReview,
    inspection?: { action: HTMLButtonElement; canCompare: () => boolean }) {
    const locate = options.onLocateSavedFile, root = host;
    if (!locate || !root) return;
    const file = locationFor(item);
    if (!file) return;
    const doc = root.ownerDocument, version = preparationVersion;
    const hint = doc.createElement('p');
    hint.id = choicesId + '-locate-hint';
    hint.textContent = 'Finding this file leaves the choice of documents to you.';
    const feedback = doc.createElement('p');
    feedback.setAttribute('role', 'status');
    let waiting = false;
    const action: HTMLButtonElement = materialButton(doc, 'Find this file in my packet', 'locate-file', () => void find(),
      false, () => !waiting && available() && !reading());
    action.dataset.materialOperation = file.operation.operationId;
    action.setAttribute('aria-describedby', hint.id);
    const group = doc.createElement('div');
    group.append(hint, action, feedback);
    area.append(group);
    if (inspection) {
      // A file check owns this receipt until Back. Closing an unresolved
      // check cannot silently reinstate an earlier file confirmation.
      let checked = false;
      inspection.action.addEventListener('click', () => {
        checked = inspection.canCompare();
      }, true);
      inspection.action.addEventListener('click', () => {
        const open = !!area.querySelector('[data-saved-cv-result]');
        if (version !== preparationVersion || host !== root || !root.isConnected || review !== item) return;
        if (group.hidden && !open && !checked && confirmedOriginal === item) confirmedOriginal = null;
        group.hidden = open || confirmedOriginal !== item;
      });
    }

    const available = (): boolean => version === preparationVersion && root === host && area.contains(action) &&
      ownsPreparationControl(action) && !doc.hidden && doc.hasFocus() && review === item &&
      !area.querySelector('[data-saved-cv-result]') && !loading && !busy && !checking && !pending && !awaitingReview && !letterBusy &&
      !draftBusy && !retainedSaveCheck?.reading && same(locationFor(item), file);
    const reading = () => {
      const selection = doc.getSelection();
      return !!selection && !selection.isCollapsed && selection.rangeCount > 0 &&
        selection.getRangeAt(0).intersectsNode(root);
    };
    async function find() {
      if (!locate || !file || !available() || reading()) return;
      const focus = doc.activeElement, intent = viewIntent, position = captureDocumentScroll(doc);
      const draft = draftTicket, letter = letterTicket, request = epoch;
      const laterText = textInteraction?.checkpoint();
      const lifetime = new AbortController();
      const retire = () => lifetime.abort();
      const listeners = { signal: lifetime.signal, capture: true };
      for (const event of ['focusin', 'focusout', 'pointerdown', 'copy', 'wheel', 'touchstart', 'visibilitychange']) {
        doc.addEventListener(event, retire, listeners);
      }
      doc.addEventListener('scroll', () => { if (!position.unchanged()) retire(); }, listeners);
      doc.addEventListener('keydown', event => {
        if (!event.repeat && !event.defaultPrevented && event.key !== 'Enter' && event.key !== ' ') retire();
      }, listeners);
      doc.addEventListener('selectionchange', () => { if (reading()) retire(); }, listeners);
      doc.defaultView?.addEventListener('blur', retire, { signal: lifetime.signal });
      const current = () => !lifetime.signal.aborted && viewIntent === intent && available() &&
        draft === draftTicket && letter === letterTicket && request === epoch &&
        doc.activeElement === focus && position.unchanged() && !laterText?.() && !reading();
      waiting = true;
      action.setAttribute('aria-busy', 'true');
      let opened = false;
      try { opened = await bounded(locate(structuredClone(file), current), options.deadlineMs ?? 10_000); }
      catch { /* Keep the same receipt and offer an ordinary return. */ }
      finally {
        waiting = false;
        action.removeAttribute('aria-busy');
        if (!opened && current()) {
          feedback.textContent = 'Could not return to the packet. Try again or use Back to packet.';
        }
        retire();
      }
    }
  }

  function showDraftLookup(entry: HTMLElement) {
    const doc = entry.ownerDocument;
    entry.replaceChildren();
    if (!savedDraft && draftSourceUnverified) {
      const status = doc.createElement('p');
      status.textContent = 'Original source could not be verified.';
      entry.append(status);
    }
    if (!savedDraft && draftReadUnavailable) {
      entry.append(materialButton(doc, 'Check for saved CV draft', 'read-cv-draft', () => void probeDraft(true), draftBusy));
    }
  }

  function draftEntry(root: HTMLElement) {
    const entry = root.querySelector<HTMLElement>('[data-material-draft-entry]');
    if (!entry) return;
    let open = root.querySelector<HTMLButtonElement>('[data-material-focus="open-cv-draft"]');
    if (savedDraft && !open) {
      open = materialButton(root.ownerDocument, 'Open saved CV draft', 'open-cv-draft', () => void openDraft());
      open.classList.replace('button-secondary', 'button-primary');
      entry.append(open);
    }
    function setDisabled(control: HTMLElement | null, disabled: boolean) {
      if (disabled) control?.setAttribute('aria-disabled', 'true');
      else control?.removeAttribute('aria-disabled');
    }
    setDisabled(open, draftBusy || busy || checking);
    const file = returnedFile;
    if (file && open) {
      const id = choicesId + '-checking-draft';
      const progress = entry.querySelector<HTMLElement>('#' + id);
      const note = file.checkingDraft ? 'Checking the saved CV draft…' : file.draftFailure;
      if (note) {
        const description = progress ?? entry.ownerDocument.createElement('p');
        description.id = id;
        if (description.textContent !== note) description.textContent = note;
        open.setAttribute('aria-describedby', id);
        if (!progress) open.after(description);
      } else if (progress) {
        progress.remove();
        open.removeAttribute('aria-describedby');
      }
    }
    let find = entry.querySelector<HTMLButtonElement>('[data-material-focus="find-export"]');
    if (file && !find) {
      const doc = entry.ownerDocument, group = doc.createElement('div'), label = doc.createElement('p');
      group.className = 'saved-cv-return';
      label.id = choicesId + '-export';
      label.textContent = `Last export · ${file.document.filename} · Version ${file.document.fileVersionId}`;
      if (file.notice) label.append(' · ' + file.notice);
      const action = materialButton(doc, 'Find exported CV', 'find-export', () => {
        if (returnedFile === file && entry.parentElement?.parentElement === host && action.parentElement === group &&
            group.parentElement === entry) {
          void findExport(file);
        }
      });
      action.setAttribute('aria-describedby', label.id);
      group.append(label, action);
      entry.append(group);
      find = action;
    }
    // The file list and an automatic draft lookup have separate owners.
    setDisabled(find, (draftBusy && !file?.checkingDraft) || busy || checking || loading || !!pending || !!awaitingReview);
    setDisabled(entry.querySelector('[data-material-focus="read-cv-draft"]'), draftBusy);
    setDisabled(root.querySelector('[data-material-focus="take-over-cv"]'),
      !!savedDraft || draftBusy || loading || busy || checking);
    if (review && draftOwnsReview(review)) {
      setDisabled(root.querySelector('[data-material-focus="save"]'), true);
    }
    return open;
  }

  function reportDraftEntry(control: HTMLButtonElement, text: string, followUp?: HTMLButtonElement | null) {
    const feedback = control.ownerDocument.createElement('p');
    feedback.id = draftEntryFeedbackId;
    feedback.className = 'feedback';
    feedback.textContent = text;
    control.after(feedback);
    control.setAttribute('aria-describedby', draftEntryFeedbackId);
    if (followUp && followUp !== control) {
      feedback.after(followUp);
      followUp.setAttribute('aria-describedby', draftEntryFeedbackId);
    }
    options.announce?.(text);
  }

  // A held Return continues to send keydowns to the new button after the
  // lookup settles. Its lifetime belongs to the physical key, not the read.
  let lookupKey: AbortController | undefined;
  const repeatedLookup = new WeakSet<Event>();
  function guardLookupKey(event: KeyboardEvent, root: HTMLElement) {
    const doc = root.ownerDocument, button = event.target;
    if (!returnedFile || event.key !== 'Enter' || event.repeat || event.isComposing || event.defaultPrevented ||
        !(button instanceof HTMLButtonElement) || button !== doc.activeElement || !root.contains(button) ||
        button.closest('[hidden], [inert], [aria-disabled="true"], :disabled')) return;
    const action = button.dataset.materialFocus;
    if (action !== 'find-export' && !(action === 'more-reviews' && returnedFile.next)) return;
    const code = (input: KeyboardEvent) => input.code ||
      (input.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD ? 'NumpadEnter' : 'Enter');
    const key = code(event);
    lookupKey?.abort();
    const owner = lookupKey = new AbortController();
    const listen = { capture: true, signal: owner.signal };
    const release = () => owner.abort();
    doc.addEventListener('keydown', input => {
      if (input.key !== 'Enter' || code(input) !== key || input.isComposing) return;
      if (!input.repeat || host !== root || !root.isConnected) { release(); return; }
      if (input.target instanceof HTMLButtonElement && root.contains(input.target)) {
        input.preventDefault();
        repeatedLookup.add(input);
      }
    }, listen);
    doc.addEventListener('keyup', input => {
      if (input.key === 'Enter' && code(input) === key) release();
    }, listen);
    doc.addEventListener('visibilitychange', () => { if (doc.hidden) release(); }, listen);
    doc.defaultView?.addEventListener('blur', release, { signal: owner.signal });
  }

  function revealPreparationFocus(node: HTMLElement) {
    const doc = node.ownerDocument;
    // Keep the 3 px outline and its 3 px offset inside the viewport.
    const height = doc.documentElement.clientHeight || doc.defaultView?.innerHeight || 0;
    const rect = node.getBoundingClientRect();
    if (!height || !rect.height) return;
    const delta = Math.min(Math.floor(rect.top - 6), Math.max(0, Math.ceil(rect.bottom + 6 - height)));
    if (delta) (doc.scrollingElement ?? doc.documentElement).scrollTop += delta;
  }

  function watchBackArrival(frame: HTMLElement, title: HTMLElement, back: HTMLButtonElement, lifetime: AbortSignal) {
    const doc = frame.ownerDocument;
    frame.addEventListener('keydown', key => {
      if (frame.parentElement !== host || draftEditor || letterEditor ||
          key.defaultPrevented || key.isComposing || key.altKey || key.metaKey || key.ctrlKey) return;
      if (key.key !== 'Tab' && !(key.shiftKey && key.key === 'Unidentified' && key.code === 'Tab')) return;
      const from = key.shiftKey
        ? Array.from(frame.querySelectorAll<HTMLElement>('button, input, textarea, select')).find(node =>
          node !== back && node.tabIndex >= 0 && !node.matches(':disabled') && !node.closest('[hidden], [inert]'))
        : title;
      if (!from || key.target !== from || doc.activeElement !== from || doc.hidden) return;
      const owner = new AbortController(), options = { signal: owner.signal, capture: true };
      const stop = () => owner.abort();
      const position = captureDocumentScroll(doc);
      for (const event of ['keyup', 'keydown', 'pointerdown', 'copy', 'wheel', 'touchstart', 'touchmove', 'visibilitychange']) {
        doc.addEventListener(event, stop, options);
      }
      doc.addEventListener('scroll', () => { if (!position.unchanged()) stop(); }, options);
      doc.addEventListener('selectionchange', () => { if (doc.getSelection()?.isCollapsed === false) stop(); }, options);
      doc.defaultView?.addEventListener('blur', stop, { signal: owner.signal });
      lifetime.addEventListener('abort', stop, { once: true, signal: owner.signal });
      // Only the default movement from this key can request a reveal.
      // Expiry removes the listeners and never moves the viewport.
      setTimeout(stop, 0);
      doc.addEventListener('focusin', event => {
        stop();
        if (key.defaultPrevented || key.eventPhase !== Event.NONE || event.relatedTarget !== from ||
          event.target !== back || doc.activeElement !== back || frame.parentElement !== host || draftEditor || letterEditor ||
          !doc.hasFocus() || doc.hidden || !position.unchanged() || doc.getSelection()?.isCollapsed === false) return;
        revealPreparationFocus(back);
      }, { signal: owner.signal });
    }, { signal: lifetime });
  }

  let preparationHeader: { section: HTMLElement; back: HTMLButtonElement; lifetime: AbortController } | undefined;
  let preparationTransfer: AbortController | undefined;
  function retirePreparationHeader() {
    preparationTransfer?.abort();
    preparationHeader?.lifetime.abort();
    preparationHeader = undefined;
  }

  function writingFields(preparation: HTMLElement) {
    return [...preparation.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('[data-material-focus="language"], [data-material-focus="excerpt"]')]
      .map(field => ({ key: field.dataset.materialFocus, value: field.value, start: field.selectionStart, end: field.selectionEnd,
        direction: field.selectionDirection, top: field.scrollTop, left: field.scrollLeft }));
  }

  // Keep the live preparation intact during a personal preferences visit. Only
  // a material request already in flight can require a new rendering on return.
  function closeWritingVisit(visit: WritingVisit, restore: boolean, restoreFocus = false) {
    if (writingVisit !== visit) return;
    writingVisit = undefined;
    const doc = visit.root.ownerDocument;
    const laterPosition = captureDocumentScroll(doc);
    visit.view?.dispose();
    visit.panel.remove();
    if (!restore || disposed || host !== visit.root || visit.preparation.parentElement !== host) return;
    visit.preparation.hidden = false;
    visit.preparation.removeAttribute('inert');
    let opener: HTMLButtonElement | null = visit.opener;
    if (visit.redraw) {
      render();
      opener = visit.root.querySelector<HTMLButtonElement>('[data-material-focus="writing-preferences"]');
    }
    for (const before of visit.fields) {
      const after = visit.root.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[data-material-focus="${before.key}"]`);
      if (!after) continue;
      if (after.dataset.materialFocus === 'language' && before.value.trim() === after.value) after.value = before.value;
      if (after.value === before.value) {
        after.setSelectionRange(before.start, before.end, before.direction ?? undefined);
        after.scrollTop = before.top;
        after.scrollLeft = before.left;
      }
    }
    if (restoreFocus && !doc.hidden && doc.activeElement === doc.body && opener?.isConnected && !opener.closest('[hidden], [inert]')) {
      visit.position.restore();
      opener.focus({ preventScroll: true });
      revealPreparationFocus(opener);
      const selection = visit.root.ownerDocument.getSelection();
      if (visit.selection && selection?.isCollapsed && visit.selection[0].isConnected && visit.selection[2].isConnected) {
        selection.setBaseAndExtent(...visit.selection);
      }
    } else {
      laterPosition.restore();
    }
  }

  function openWritingPreferences(preparation: HTMLElement, opener: HTMLButtonElement) {
    const root = host, adapter = options.writingPreferences, navigate = options.onWritingCareerProfile;
    if (!root || !adapter || !navigate || !context.campaignId || context.pantaContextId || writingVisit || kind !== 'letter' || !ownsPreparationControl(opener) || preparation.parentElement !== root) return;
    const hadLocalChoice = !!localAttempt;
    invalidateLocalChoice();
    const visit = holdWritingPreparation(root, preparation, opener);
    if (hadLocalChoice) visit.redraw = true;
    const generation = ++writingVisitGeneration;
    root.append(visit.panel);
    visit.view = mountWritingPreferences(visit.panel, {
      origin: 'letter', adapter, makeOperationId: options.makeId ?? newGoalId, workspace: options.cvDraftWorkspace,
      onReturn: restoreFocus => closeWritingVisit(visit, true, restoreFocus),
      onCareerProfile(restoreFocus) {
        if (writingVisit !== visit) return;
        closeWritingVisit(visit, true, restoreFocus);
        const intent = viewIntent;
        const current = () => !disposed && host === root && root.isConnected && !writingVisit &&
          generation === writingVisitGeneration && viewIntent === intent;
        navigate(current, () => {
          if (!current()) return null;
          const original = root.querySelector<HTMLElement>('.material-preparation');
          const control = original?.querySelector<HTMLButtonElement>('[data-material-focus="writing-preferences"]');
          if (!original || !control || !ownsPreparationControl(control)) return null;
          const held = holdWritingPreparation(root, original, control);
          return restore => closeWritingVisit(held, true, restore);
        });
      },
    });
  }

  // During Career profile the live preparation has no writing grant, but its
  // pending results still belong to this preparation. Defer redraws until Back.
  function holdWritingPreparation(root: HTMLElement, preparation: HTMLElement, opener: HTMLButtonElement): WritingVisit {
    const doc = root.ownerDocument, selection = doc.getSelection();
    const range = selection && !selection.isCollapsed && selection.anchorNode && selection.focusNode &&
      preparation.contains(selection.anchorNode) && preparation.contains(selection.focusNode)
      ? [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset] as const : undefined;
    const visit: WritingVisit = { root, preparation, opener, panel: doc.createElement('div'), fields: writingFields(preparation), selection: range,
      position: captureDocumentScroll(doc), redraw: false };
    // Retire pending source reads without replacing the live preparation or its selection.
    inputCheck?.renew();
    writingVisit = visit;
    withdrawLocalRetry();
    if (presentingLocal) {
      retireLocalPreparation();
      visit.redraw = true;
    } else if (awaitingLocal && !sourceRead && (busy || checking)) {
      epoch++;
      busy = false; checking = false;
      message = localUnconfirmed();
      visit.redraw = true;
    }
    retainedPageSelection?.controller.abort();
    if (retainedSaveDisplay && !retainedSaveDisplay.signal.aborted) { retainedSaveDisplay.abort(); visit.redraw = true; }
    lookupKey?.abort();
    preparation.hidden = true;
    preparation.setAttribute('inert', '');
    return visit;
  }

  function render(focus?: string, force = false, recoveryFocus?: 'preserve' | 'reveal' | 'page', initial = false) {
    if (writingVisit) { writingVisit.redraw = true; return; }
    if (!host || disposed || draftEditor || letterEditor) return; const root = host, doc = root.ownerDocument;
    retireInputCheck();
    const renderVersion = ++preparationVersion;
    retainedSaveDisplay?.abort();
    const page = recoveryFocus === 'page';
    const activeDocument = root.isConnected && !doc.hidden && doc.hasFocus();
    const scroll = activeDocument && (page || recoveryFocus === 'preserve') ? captureDocumentScroll(doc) : undefined;
    const focused = doc.activeElement;
    clearLocalSources();
    const active = activeDocument && focused instanceof HTMLElement && root.contains(focused) ? focused : null;
    const old = active?.dataset.materialFocus;
    const keepVisible = page && active && old && old !== 'back' ? visibleMaterialFocus(active) : undefined;
    const original = active?.dataset.materialOperation;
    const caret = active instanceof HTMLTextAreaElement || active instanceof HTMLInputElement && active.type === 'text'
      ? { start: active.selectionStart, end: active.selectionEnd, direction: active.selectionDirection,
        top: active.scrollTop, left: active.scrollLeft, value: active.value } : null;
    const button = (label: string, key: string, action: () => void, disabled = false) =>
      materialButton(doc, label, key, action, disabled);
    // A window can lose focus with Back still active in its document.
    // Keep that header connected without giving it navigation ownership.
    const header = preparationHeader;
    const keep = !force && header?.section.parentElement === root && header.back.parentElement === header.section &&
      (initial || focused === header.back) ? header : undefined;
    const section = keep?.section ?? doc.createElement('section');
    const backHeld = () => busy || checking || !!pending;
    if (keep) {
      while (keep.back.nextSibling) keep.back.nextSibling.remove();
      if (backHeld()) keep.back.setAttribute('aria-disabled', 'true');
      else keep.back.removeAttribute('aria-disabled');
    } else {
      retirePreparationHeader();
      section.className = 'profile material-preparation';
      const heading = doc.createElement('h1');
      heading.textContent = 'Prepare a document';
      heading.tabIndex = -1;
      heading.dataset.materialFocus = 'heading';
      const intro = doc.createElement('p');
      intro.className = 'intro';
      intro.textContent = 'Kareero assembles this starting draft on this device from the facts and narrative you choose. It does not use a model or send a document. The draft can be incomplete. The name and contact details you saved in Career profile go on it too.';
      const back: HTMLButtonElement = materialButton(doc, 'Back to packet', 'back', () => { retireInputCheck(); options.onBack(); },
        backHeld(), () => preparationHeader?.back === back && section.parentElement === host && !backHeld());
      const lifetime = new AbortController();
      preparationHeader = { section, back, lifetime };
      section.append(heading, intro, back);
      watchBackArrival(section, heading, back, lifetime.signal);
    }
    const entry = doc.createElement('div'); entry.dataset.materialDraftEntry = '';
    showDraftLookup(entry);
    section.append(entry);
    const status = doc.createElement('p');
    status.dataset.materialMessage = '';
    status.textContent = message;
    if (awaitingReview) {
      const feedback = documentRecoveryFeedback(status,
        button(awaitingLocal ? 'Check this local letter' : 'Check this review', 'check-review', () => void checkReview(), loading || busy || checking),
        'campaign-review-recovery-status');
      if (awaitingLocal && localRetryAllowed) {
        const retry = button('Retry this local preparation', 'retry-local-letter', () => void prepareLocalLetter(true), loading || busy || checking);
        retry.setAttribute('aria-describedby', status.id);
        feedback.append(retry);
      }
      section.append(feedback);
    } else if (message) {
      status.className = 'feedback';
      section.append(status);
      if (message === preparationUnreadableWords) section.append(contactProfileButton(doc));
    }
    if (pending && !busy) section.append(button(checking ? 'Checking save…' : 'Check this save', 'check', () => void check(), checking));
    const form = doc.createElement('section'); form.className = 'material-choices';
    const h = doc.createElement('h2'); h.textContent = 'Choose what to include'; h.tabIndex = -1; h.dataset.materialFocus = 'sources-heading'; form.append(h);
    if (loading) { const p = doc.createElement('p'); p.textContent = 'Loading confirmed facts and saved sources…'; form.append(p); }
    const langLabel = doc.createElement('label'), lang = doc.createElement('input');
    lang.id = langLabel.htmlFor = `${choicesId}-language`;
    const examples = doc.createElement('span');
    examples.className = 'optional';
    examples.textContent = ' (language code, for example en or fr-CH)';
    langLabel.append('Document language', examples);
    lang.dataset.materialFocus = 'language';
    lang.value = language;
    lang.disabled = loading || busy || !!pending || !!awaitingLocal;
    form.append(langLabel, lang);

    const typeLabel = doc.createElement('label'), type = doc.createElement('select');
    type.id = typeLabel.htmlFor = `${choicesId}-kind`;
    typeLabel.textContent = 'Document type';
    type.dataset.materialFocus = 'kind';
    type.disabled = loading || busy || !!pending || !!awaitingLocal;
    for (const [value, name] of [['letter', 'Cover letter'], ['cv', 'CV variant']] as const) { const option = doc.createElement('option'); option.value = value; option.textContent = name; type.append(option); }
    type.value = kind;
    type.onchange = () => {
      if (!ownsPreparationControl(type) || type.disabled) return;
      if ((type.value !== 'cv' && type.value !== 'letter') || kind === type.value) return;
      kind = type.value;
      editPreparation();
    };
    form.append(typeLabel, type);
    let writingControl: HTMLButtonElement | undefined;
    if (context.campaignId && !context.pantaContextId && options.writingPreferences && options.onWritingCareerProfile) {
      const control: HTMLButtonElement = button('Writing preferences', 'writing-preferences', () => openWritingPreferences(section, control));
      control.addEventListener('keydown', event => { if (event.key === 'Enter' && event.repeat) event.preventDefault(); });
      control.hidden = kind !== 'letter';
      form.append(control);
      writingControl = control;
    }
    if (!loading && !preparationNotice && !facts.length) { const p = doc.createElement('p'); p.textContent = 'No confirmed facts are available. Confirm a fact or choose a saved narrative.'; form.append(p); }
    for (const fact of facts) {
      const wrapper = doc.createElement('div'), label = doc.createElement('label'), box = doc.createElement('input');
      wrapper.className = 'material-fact';
      box.id = label.htmlFor = `${choicesId}-fact-${fact.id}`;
      box.type = 'checkbox';
      box.checked = selected.has(fact.id);
      box.disabled = busy || !!pending || !!awaitingLocal;
      box.dataset.materialFocus = `fact-${fact.id}`;
      const source = doc.createElement('span');
      source.className = 'optional';
      source.textContent = ` · Source: ${fact.source}`;
      label.append(fact.contribution, source);
      wrapper.append(box, label);
      box.onchange = () => {
        if (!ownsPreparationControl(box) || box.disabled) return;
        if (box.checked === selected.has(fact.id)) return;
        if (box.checked) selected.set(fact.id, { revision: fact.revision, wording: fact.contribution });
        else selected.delete(fact.id);
        editPreparation();
      };
      form.append(wrapper);
    }
    const holdChoice = busy || loading || !!pending || !!awaitingLocal;
    for (const item of narratives) {
      const line = doc.createElement('div'), key = `narrative-${item.fileVersionId}`;
      line.append(doc.createTextNode(`${item.filename} `),
        button('Read this narrative', key, () => void readNarrative(item, 0, key), holdChoice));
      form.append(line);
    }
    if (cursor) form.append(button('Load more sources', 'more', () => void more(), busy || loading || !!pending));
    if (narrative) {
      const label = doc.createElement('label'); label.textContent = 'Selected narrative excerpt';
      const area = doc.createElement('textarea');
      area.value = narrative.excerpt; area.dataset.materialFocus = 'excerpt';
      // Reading another part can take time. Editing this excerpt supersedes
      // that choice without authorizing Review or Save while the read runs.
      area.disabled = busy && sourceRead?.ticket !== epoch || !!pending || !!awaitingLocal;
      const currentField = () => !disposed && !writingVisit && host === root && root.contains(area);
      let composingExcerpt = false;
      area.addEventListener('compositionstart', () => {
        composingExcerpt = true;
        if (currentField() && sourceRead?.ticket === epoch) sourceRead.composing = area;
        if (currentField()) inputCheck?.refresh(true);
      });
      const edited = (event: Event) => {
        if (!currentField() || !narrative) return;
        if (event.type === 'compositionend') composingExcerpt = false;
        const read = sourceRead?.ticket === epoch ? sourceRead : undefined;
        if (event.type === 'blur' && !read) return;
        if (read) {
          if (event instanceof InputEvent && event.isComposing) read.composing = area;
          if (event.type === 'compositionend') read.compositionEnded = area;
          if (event.type === 'compositionend' || event.type === 'blur') read.composing = undefined;
        }
        // A paste can replace the selected occurrence with identical text.
        // Only a new selection from the original part can identify it again.
        if (area.value !== narrative.excerpt || (event.type === 'input' && !editedExcerpt)) {
          viewIntent++;
          selectedPassage = null;
          editedExcerpt = true;
          narrative.excerpt = area.value;
          inputCheck?.refresh(event instanceof InputEvent && event.isComposing);
          review = null;
        }
        // The pending read will redraw once all presses, selections and
        // composition have ended. Keep this exact field through that wait.
        if (read) return;
        if (!(event instanceof InputEvent && event.isComposing)) render('excerpt');
      };
      area.addEventListener('input', edited);
      area.addEventListener('compositionend', edited);
      area.addEventListener('blur', edited);
      label.append(area); form.append(label);
      const passage = doc.createElement('div');
      passage.className = 'narrative-passage';
      const location = doc.createElement('p');
      location.id = `${choicesId}-passage`;
      location.textContent = selectedPassage
        ? `Characters ${selectedPassage.pageOffset + selectedPassage.start + 1}–${selectedPassage.pageOffset + selectedPassage.end} in the saved narrative.`
        : editedExcerpt ? 'Restore the full part to select from the original text.'
          : 'Select a passage to include just those words.';
      area.setAttribute('aria-describedby', location.id);
      const feedback = doc.createElement('p');
      feedback.dataset.passageFeedback = '';
      feedback.className = 'feedback';
      feedback.hidden = true;
      const present = (note: string) => {
        const owned = doc.hasFocus() && (doc.activeElement === area || passage.contains(doc.activeElement));
        feedback.hidden = false;
        if (owned && !options.announce) feedback.setAttribute('role', 'status');
        else feedback.removeAttribute('role');
        feedback.textContent = note;
        if (owned) options.announce?.(note);
      };
      const available = () => renderVersion === preparationVersion && currentField() && !composingExcerpt &&
        !sourceRead && !busy && !loading && !pending && !checking && !awaitingReview && !area.disabled;
      const held = holdChoice || checking || !!awaitingReview;
      const applyPassage = (next: NarrativePassage | null) => {
        if (!narrative || !available()) return;
        const previous = selectedPassage;
        const owned = doc.hasFocus() && (doc.activeElement === area || passage.contains(doc.activeElement));
        selectedPassage = next;
        editedExcerpt = false;
        narrative.excerpt = next?.selectedText ?? narrativePage;
        if (review) message = '';
        review = null;
        sourceFeedback = undefined;
        const updated = render(owned ? 'excerpt' : undefined, false, owned ? undefined : 'preserve');
        if (!(updated instanceof HTMLTextAreaElement) || !owned || doc.activeElement !== updated ||
          !ownsPreparationControl(updated) || !doc.hasFocus()) return;
        if (!next && previous) {
          const chars = [...narrativePage];
          updated.setSelectionRange(chars.slice(0, previous.start).join('').length, chars.slice(0, previous.end).join('').length);
        } else {
          updated.setSelectionRange(0, 0);
          updated.scrollTop = 0;
        }
        revealSavedCvControl(updated, updated.labels[0] ?? updated);
        const note = next ? 'Selected text included.' : 'Full part restored.';
        if (options.announce) options.announce(note);
        else {
          const status = doc.createElement('span');
          status.className = 'visually-hidden';
          status.setAttribute('role', 'status');
          root.append(status);
          status.textContent = note;
        }
      };
      passage.append(location);
      if (!editedExcerpt) {
        const useSelection = materialButton(doc, 'Use selected text', 'use-narrative-selection', () => {
          if (!narrative) return;
          const source = { fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest,
            text: narrativePage, offset: narrativeOffset };
          const next = chooseNarrativePassage(source, selectedPassage, area.value, area.selectionStart, area.selectionEnd);
          if (!next) {
            present('Select complete words or characters in the excerpt above, then choose Use selected text.');
            return;
          }
          applyPassage(next);
        }, held, available);
        useSelection.setAttribute('aria-describedby', location.id);
        passage.append(useSelection);
      }
      if (editedExcerpt || selectedPassage) {
        passage.append(materialButton(doc, 'Restore full part', 'restore-narrative-part', () => applyPassage(null), held, available));
      }
      passage.append(feedback);
      form.append(passage);
      if (!narrativePage.includes(narrative.excerpt)) {
        const p = doc.createElement('p');
        p.textContent = 'Choose an excerpt from the displayed source without adding new wording.';
        form.append(p);
      }
      const item = narratives.find(value => value.fileVersionId === narrative?.fileVersionId && value.contentDigest === narrative?.contentDigest);
      if (item && narrativeOffset > 0) form.append(button('Previous part', 'previous-narrative',
        () => void readNarrative(item, Math.max(0, narrativeOffset - 2400), 'previous-narrative'), holdChoice));
      if (item && narrativeNext !== null) form.append(button('Next part', 'next-narrative',
        () => void readNarrative(item, narrativeNext!, 'next-narrative'), holdChoice));
      form.append(button('Remove narrative', 'remove-narrative', () => {
        narrative = null; narrativePage = ''; narrativeOffset = 0; narrativeNext = null;
        selectedPassage = null; editedExcerpt = false;
        sourceFeedback = undefined; review = null; render('heading');
      }, busy || !!pending || !!awaitingLocal));
    }
    const reviewDraft = button('Review draft text', 'review', () => void create(), !ready());
    form.append(reviewDraft);
    const readInputs = service.checkLetterInputs;
    function makeInputCheck() {
      if (kind !== 'letter' || !readInputs || !letterPublication || loading || pending || awaitingReview ||
          (context.pantaContextId ? !expectedPublication || !samePublication(letterPublication, expectedPublication)
            : !context.campaignId)) return;
      const control = createLetterInputCheck(doc, {
        publication: letterPublication,
        request,
        describeId: choicesId + '-model-inputs',
        eligible: () => !awaitingLocal && ready(),
        current: choice => renderVersion === preparationVersion && !disposed && !writingVisit && !draftEditor &&
          !letterEditor && host === root && root.contains(form) && sameLocalChoice(choice),
        read: (choice, publication) => bounded(readInputs(choice, publication), options.deadlineMs ?? 10_000),
      });
      return { ...control, renew() {
        if (inputCheck?.panel !== control.panel) return;
        retireInputCheck();
        inputCheck = makeInputCheck();
        if (inputCheck) control.panel.replaceWith(inputCheck.panel);
        else control.panel.remove();
      } };
    }
    inputCheck = makeInputCheck();
    if (inputCheck) form.append(inputCheck.panel);
    let localSection: HTMLElement | undefined;
    function refreshLocalControls() {
      if (!localSection) return;
      clearLocalSources();
      const attempt = localChoice();
      localSection.replaceChildren();
      localSection.hidden = kind !== 'letter' || !localLetterLanguage(language);
      if (localSection.hidden) return;
      const title = doc.createElement('h3'); title.textContent = 'Prepare a local cover letter';
      const detail = doc.createElement('p');
      detail.textContent = 'Local composition uses the selected confirmed facts and literal excerpt in their original wording and language. No application is sent. Review draft text remains the source-only choice.';
      const supported = doc.createElement('p');
      supported.textContent = `Local document language: ${language === 'it' ? 'Italian (it)' : 'Swiss French (fr-CH)'}. The supported direction is “Use short sentences”, “Usa frasi brevi” or “Utilisez des phrases courtes”, optionally followed by a period.`;
      const status = doc.createElement('p'); status.className = 'local-letter-status'; status.setAttribute('role','status');
      status.textContent = attempt?.message ?? (!selected.size ? 'Choose at least one confirmed fact.' : 'Check the local writing direction before composing.');
      localSection.append(title,detail,supported,status);
      if (attempt?.message === preparationUnreadableWords) localSection.append(contactProfileButton(doc));
      const check = button(attempt?.checking ? 'Checking local letter direction…' : 'Check local letter direction',
        'check-local-letter', () => void checkLocalDirection(), !localReady() || !!attempt?.checking || !!awaitingLocal);
      localSection.append(check);
      if (attempt?.expected && !awaitingLocal) {
        const chosen = attempt.expected;
        const direction = doc.createElement('p'); direction.textContent = localDirectionExplanation(chosen.direction);
        localSection.append(direction);
        const reader = localDirectionSource(doc, options.writingPreferences!, chosen.direction,
          () => localAttempt === attempt && !writingVisit && !disposed,
          () => {
            if (localAttempt !== attempt) return;
            invalidateLocalChoice();
            say('The writing direction changed. Check a fresh local letter choice.');
            render(undefined,false,'preserve');
          });
        localSources.push(reader); localSection.append(reader.panel);
        localSection.append(button('Prepare local letter', 'prepare-local-letter', () => void createLocalLetter(attempt),
          !localReady() || attempt.checking));
      }
    }
    if (eligibleLocalRoute()) {
      localSection = doc.createElement('section'); localSection.className = 'local-letter-choice';
      refreshLocalControls();
      form.append(localSection);
    }
    section.append(form);
    let preview: HTMLElement | undefined;
    let composingLanguage = false;
    lang.addEventListener('compositionstart', () => {
      if (!ownsPreparationControl(lang) || lang.disabled) return;
      composingLanguage = true;
      inputCheck?.refresh(true);
      reviewDraft.setAttribute('aria-disabled', 'true');
    });
    function editPreparation() {
      // Keep controls and their labels connected. Only the obsolete review
      // and its own save feedback belong to the earlier choices.
      viewIntent++;
      if (writingControl) writingControl.hidden = kind !== 'letter';
      // A local letter choice belongs to the exact language, kind and sources.
      localChoice();
      refreshLocalControls();
      // The source check belongs to letters only. Add or remove it in place.
      if (kind !== 'letter') {
        inputCheck?.panel.remove();
        retireInputCheck();
      } else if (!inputCheck) {
        inputCheck = makeInputCheck();
        if (inputCheck) reviewDraft.after(inputCheck.panel);
      }
      inputCheck?.refresh(composingLanguage);
      root.querySelector('[data-material-source-announcement]')?.remove();
      if (review && !pending) {
        retainedSaveDisplay?.abort();
        review = null;
        preview?.remove();
        if (!awaitingReview) {
          status.remove();
          message = '';
        }
      }
      if (composingLanguage || !ready()) reviewDraft.setAttribute('aria-disabled', 'true');
      else reviewDraft.removeAttribute('aria-disabled');
    }
    function changeLanguage(event: Event) {
      if (!ownsPreparationControl(lang) || lang.disabled) return;
      if (event.type === 'compositionend') composingLanguage = false;
      else if (event instanceof InputEvent && event.isComposing) composingLanguage = true;
      const previousLanguage = language;
      language = lang.value.trim();
      if (previousLanguage !== language) {
        inputCheck?.renew();
        invalidateLocalChoice();
      }
      editPreparation();
    }
    lang.addEventListener('input', changeLanguage);
    lang.addEventListener('compositionend', changeLanguage);
    if (review) {
      rememberLetter(review);
      const current = review, id = current.operation.operationId;
      const cvHeld = current.draft.request.kind === 'cv' && fileHeld(id);
      const fileHold = letterFileHold(review, knownLetter(review).document, earlierRecordedFile(review));
      const area = doc.createElement('section'), title = doc.createElement('h2'); title.tabIndex = -1;
      title.dataset.materialFocus = 'review-heading';
      title.textContent = cvHeld ? 'Retained CV' : fileHold ? 'Retained cover letter' :
        review.state === 'saved' ? 'Saved document' : 'Review draft text';
      area.append(title);
      appendMaterialText(area, review, narratives);
      const ofSavedDraft = draftOwnsReview(review) ||
        reviewMembership === 'member' && review.draft.request.kind === 'cv';
      const local = !!review.localLetter;
      // A draft which could not be read again may hold other details by now.
      const draftWords = () => {
        const held = ofSavedDraft && !draftReadUnavailable ? savedDraft?.review.draft : undefined;
        return { draftHolds: held,
          remedy: ofSavedDraft ? held ? 'Open the saved CV draft and choose Use my new contact details.'
              : 'Open the saved CV draft to see which contact details it holds.'
            : local ? 'Check the local letter direction and prepare the letter again to use them.'
            : 'Choose what to include, then Review draft text to prepare it again with them.' };
      };
      area.append(contactNotices.node(doc, {
        key: id, draft: review.draft,
        text: review.localLetter ? localLetterTexts(review.localLetter) : undefined,
        ...draftWords(),
      }));
      sayDraftAgain = () => contactNotices.update(draftWords());
      if (review.localLetter && options.writingPreferences) {
        const selectedReview = review;
        const reader = localDirectionSource(doc, options.writingPreferences, review.localLetter.direction,
          () => !disposed && review === selectedReview && !writingVisit);
        localPreviewSource = reader; area.append(reader.panel);
      }
      if (fileHold) {
        const status = doc.createElement('p');
        status.dataset.materialLetterCustody = '';
        status.textContent = fileHold;
        area.append(status);
      }
      const note = doc.createElement('p'); note.textContent = 'Check the wording and sources. This text review does not preview the Word document layout.'; area.append(note);
      if (review.state === 'save_pending' && !passiveReview) { pending = review; const note = doc.createElement('p'); note.textContent = 'This save remains unconfirmed. Check the same save.'; area.append(note); }
      if (review.state === 'save_pending' && passiveReview && options.readLetter && review.draft.request.kind === 'letter') {
        const item = review;
        const check = retainedSaveCheck && sameOperation(retainedSaveCheck.operation, item.operation) ? retainedSaveCheck : null;
        const status = doc.createElement('p');
        status.textContent = check?.message ?? (item.letterFileCustody?.status === 'pending'
          ? 'The original save is pending. Check the same save.'
          : 'This save remains unconfirmed. Check the same save.');
        const announcement = doc.createElement('span');
        announcement.id = 'retained-letter-save-announcement';
        announcement.className = 'visually-hidden';
        announcement.setAttribute('role', 'status');
        announcement.setAttribute('aria-label', 'Original cover letter save status');
        announcement.setAttribute('aria-live', 'polite');
        announcement.setAttribute('aria-atomic', 'true');
        const feedback = documentRecoveryFeedback(status,
          button('Check this save', 'check-retained-letter-save', () => void checkRetainedLetterSave(item), !!check?.reading),
          'retained-letter-save-status');
        feedback.append(announcement);
        area.append(feedback);
      }
      const currentDraftReview = draftOwnsReview(review);
      if ((reviewMembership === 'member' || currentDraftReview) && review.state === 'reviewed') {
        const detail = doc.createElement('p');
        detail.textContent = 'This is a retained CV revision. Open the saved CV draft to save its current file.';
        area.append(detail);
      }
      if (reviewMembership === 'unavailable' && options.cvDrafts && review.draft.request.kind === 'cv') {
        area.append(button('Check saved CV draft status', 'check-draft-membership', () => void open(review!), busy || loading));
      }
      if (options.cvDrafts && review.draft.request.kind === 'cv' && !savedDraft && !passiveReview && !cvHeld && reviewMembership === 'nonmember') {
        area.append(button('Take over editing', 'take-over-cv', () => void openDraft(review!), draftBusy || loading || busy || checking));
      }
      if (options.readLetter && review.draft.request.kind === 'letter') {
        const selectedReview = review;
        const edit = button('Edit letter', 'edit-letter', () => void openLetter(selectedReview), letterBusy || loading || busy || checking || !!pending);
        const feedback = doc.createElement('p');
        feedback.id = 'campaign-letter-entry-status';
        feedback.setAttribute('role', 'status');
        edit.setAttribute('aria-describedby', feedback.id);
        const status = letterFeedback && sameOperation(letterFeedback.operation, selectedReview.operation) ? letterFeedback : null;
        feedback.textContent = status?.message ?? '';
        area.append(edit, feedback);
        if ((status?.history || fileHold) && options.onLetterHistory) {
          area.append(button('Document review history', 'letter-history', () => showLetterHistory(selectedReview)));
        }
      }
      // Said before the person relies on the letter, beside the action which saves it.
      if (review.localLetter && review.state === 'reviewed') {
        const notice = doc.createElement('p');
        notice.textContent = personalLetterNotice;
        area.append(notice);
      }
      if (cvHeld) {
        const status = doc.createElement('p');
        status.dataset.materialOriginalFile = '';
        status.textContent = heldFile(id);
        const controls = doc.createElement('div');
        controls.dataset.savedCvReceipt = '';
        const check = button('Recheck saved file', 'inspect-file', () => void open(current), loading || busy || checking);
        check.dataset.materialOperation = id;
        check.setAttribute('aria-label', `Recheck saved file · Review ${id}`);
        controls.append(check);
        area.append(status, controls);
      } else if (review.state === 'reviewed' && !passiveReview && !currentDraftReview && reviewMembership === 'nonmember') {
        const operation = review.operation;
        area.append(button('Save this document', 'save', () => void save(operation), loading || busy || !!pending));
      } else if (review.state === 'reviewed' && passiveReview && review.localLetter) {
        area.append(button('Review this letter before saving', 'present-local-letter', () => void presentLocalLetter(current),
          loading || busy || checking || !!pending || !!awaitingReview));
      } else if (review.document) {
        const version = doc.createElement('p');
        version.dataset.materialOriginalFile = '';
        version.textContent = letterFeedback?.fileUnconfirmed && sameOperation(letterFeedback.operation, review.operation)
          ? `Last confirmed file: ${materialFileIdentity(review.document)}`
          : `Saved version: ${review.document.fileVersionId}`;
        area.append(version);
        if (receipts && review.draft.request.kind === 'cv') {
          const selection = receipts.select(review, 'material_receipt');
          if (selection) {
            version.append(` · ${selection.document.filename}`);
            const control = savedCvReceiptControl(doc, selection, () => !disposed && host === root && section.parentElement === root &&
              renderVersion === preparationVersion && review === current && !fileHeld(id) && !loading && !busy && !checking && !draftEditor && !letterEditor);
            control.action.dataset.materialFocus = 'inspect-file';
            control.action.dataset.materialOperation = id;
            if (loading || busy || checking) control.action.setAttribute('aria-disabled', 'true');
            area.append(control.panel);
            appendFileLocation(area, current, { action: control.action, canCompare: selection.canCompare });
          } else version.append(' · Unconfirmed. Refresh saved drafts to recheck this file.');
        } else if (review.draft.request.kind === 'letter') appendFileLocation(area, current);
      }
      preview = area;
      section.append(area);
    }
    const history = doc.createElement('section'), hh = doc.createElement('h2'); hh.textContent = 'Saved drafts and documents'; hh.tabIndex = -1; hh.dataset.materialFocus = 'history-heading'; history.append(hh);
    const notice = doc.createElement('p');
    if (preparationNotice) {
      notice.id = 'saved-cv-preparation-status';
      notice.className = 'supporting';
      notice.textContent = preparationNotice;
      history.append(notice);
    }
    for (const item of reviews) {
      const row = doc.createElement('p'); row.className = 'supporting';
      const id = item.operation.operationId;
      // Open must recheck the original CV if a later page changes its kind.
      const letter = item.draft.request.kind === 'letter' && !receipts?.last(id);
      const held = !letter && fileHeld(id);
      const file = item.document;
      const label = held ? heldFile(id) + (receipts?.last(id) ? '' : ` · Review ${id}`)
        : file ? `${file.filename} · ${letter ? 'Cover letter' : 'CV'} · Version ${file.fileVersionId}`
        : letter ? `Cover letter · Review ${id}`
        : `CV review · ${item.state === 'save_pending' ? 'Save pending' : 'No saved file'} · ${id}`;
      const openReview = button('Open', `open-${item.operation.operationId}`, () => {
        if (section.parentElement === host && !disposed) void open(item);
      }, busy || checking || !!pending || loading && (!!options.readLetter && letter || !!receipts?.last(item.operation.operationId)));
      openReview.setAttribute('aria-label', `Open ${label}`);
      if (!letter) row.classList.add('saved-cv-choice');
      row.append(doc.createTextNode(label + ' '), openReview);
      history.append(row);
      if (item.localLetter && localReadRefusals.has(operationKey(item.operation))) localReadFeedback(openReview, item.operation, false);
    }
    // A held record does not say which vacancy it was made for, so these cover the whole goal.
    const goalWide = doc.createElement('div'), goalWideNote = doc.createElement('p');
    goalWideNote.id = choicesId + '-goal-wide'; goalWideNote.className = 'supporting';
    goalWideNote.textContent = 'These saved documents belong to this goal. Kareero cannot tell for which vacancy they were made.';
    goalWide.setAttribute('role', 'group'); goalWide.setAttribute('aria-labelledby', goalWideNote.id);
    goalWide.append(goalWideNote);
    for (const held of heldLocalLetters.values()) {
      const row = doc.createElement('p'); row.className = 'supporting';
      row.textContent = `Local cover letter unavailable · Review ${held.operation.operationId} `;
      if (options.onLetterHistory) row.append(button('Check this review', `open-${held.operation.operationId}`, () =>
        options.onLetterHistory?.({ original: structuredClone(held.operation), file: null }), busy || checking || !!pending || loading));
      goalWide.append(row);
    }
    for (const unread of unreadableReviews.values()) {
      const row = doc.createElement('p'); row.className = 'supporting';
      const words = unreadableReviewWords(unread);
      row.textContent = `${words.title} · Review ${unread.operationId}. ${words.nextStep}`;
      goalWide.append(row);
    }
    if (heldLocalLetters.size || unreadableReviews.size) history.append(goalWide);
    const paging = doc.createElement('div'); paging.className = 'actions supporting';
    if (reviewCursor) {
      const next = button('Load more saved drafts', 'more-reviews', () => void moreReviews(), busy || checking || !!pending || loading);
      if (returnedFile?.next === reviewCursor) {
        const note = doc.createElement('p');
        note.id = choicesId + '-export-page';
        note.textContent = `Check older drafts for ${returnedFile.document.filename} · Version ${returnedFile.document.fileVersionId}`;
        next.setAttribute('aria-describedby', note.id);
        history.append(note);
      }
      paging.append(next);
    }
    const refresh = button('Refresh saved drafts', 'refresh', () => void load(true), busy || checking || !!pending || loading);
    if (preparationNotice) refresh.setAttribute('aria-describedby', notice.id);
    paging.append(refresh);
    history.append(paging);
    if (sourceFeedback) {
      const result = sourceFeedback.text === preparationNotice ? notice : doc.createElement('p');
      result.dataset.materialSourceFeedback = '';
      if (result !== notice) {
        result.className = 'feedback';
        result.textContent = sourceFeedback.text;
        (sourceFeedback.history ? history : form).append(result);
      }
    }
    section.append(history);
    if (!keep) root.replaceChildren(section);
    draftEntry(root);
    const target = activeDocument && (old || force) ? focus ?? old : undefined;
    let restored: HTMLElement | undefined;
    if (target) {
      const controls = Array.from(root.querySelectorAll<HTMLElement>('[data-material-focus]'));
      const find = (key: string) => controls.find(el => el.dataset.materialFocus === key);
      let node = find(target);
      if (page && target === old) {
        if (original && node?.dataset.materialOperation !== original) node = find('open-' + original);
        if (!node) {
          if (target === 'more-reviews') node = hh;
          else if (target === 'more' || target.startsWith('narrative-') || target.startsWith('fact-')) node = h;
          else if (target === 'next-narrative' || target === 'previous-narrative') node = find('excerpt') ?? h;
          else node = refresh;
        }
      }
      restored = node;
      if (initial && force && node) {
        const position = captureDocumentScroll(doc);
        node.focus({ preventScroll: true });
        if (doc.activeElement === node && position.unchanged()) revealPreparationFocus(node);
      } else if (node && recoveryFocus) {
        focusDocumentRecovery(node, recoveryFocus === 'reveal' && target === 'check-review');
      } else if (initial) {
        if (node && node !== active) node.focus({ preventScroll: true });
      } else if (node && focus === 'review-heading' && passiveReview && review && review === confirmedOriginal &&
          old === 'open-' + review.operation.operationId && review.draft.request.kind === 'letter' && review.document) {
        const position = captureDocumentScroll(doc);
        node.focus({ preventScroll: true });
        if (doc.activeElement === node && !doc.hidden && doc.hasFocus() && position.unchanged()) {
          revealWorkspaceControl(node);
        }
      } else if (returnedFile && focus === target && (target === 'find-export' || target === 'more-reviews')) {
        node?.focus({ preventScroll: true });
      } else node?.focus();
      if (returnedFile && node instanceof HTMLButtonElement && !recoveryFocus && focus === target) {
        if (target === 'open-cv-draft') revealSavedCvControl(node, find('find-export'));
        else if (target === 'find-export' || target === 'more-reviews') {
          revealSavedCvControl(node, doc.getElementById(node.getAttribute('aria-describedby') ?? '') ?? node);
        } else if (target === 'open-' + returnedFile.operation.operationId) revealPreparationButton(node);
      }
      if (node && !recoveryFocus && review?.draft.request.kind === 'cv' && review.document) {
        if (target === 'inspect-file') revealSavedCvControl(node, root.querySelector('[data-material-original-file]') ?? node);
        if (target === 'refresh') {
          const listed = root.querySelector(`[data-material-focus="open-${review.operation.operationId}"]`)?.parentElement;
          revealSavedCvControl(node, listed && fileHeld(review.operation.operationId) ? listed : node);
        }
      }
      if ((node instanceof HTMLTextAreaElement || node instanceof HTMLInputElement && node.type === 'text') && caret && target === old) {
        node.setSelectionRange(caret.start, caret.end, caret.direction ?? undefined);
        if (node.value === caret.value) {
          node.scrollTop = caret.top;
          node.scrollLeft = caret.left;
        }
      }
    }
    scroll?.restore();
    if (restored) keepVisible?.(restored);
    // Install after restoration. Forward and reverse Tab can leave a button
    // flush with the edge. A later redraw or scroll must not reveal it again.
    preparationTransfer?.abort();
    const transfer = preparationTransfer = new AbortController();
    const listenOnSection = { signal: transfer.signal };
    let visit: { input: KeyboardEvent | PointerEvent; owner: AbortController } | undefined;
    function expectTransfer(input: KeyboardEvent | PointerEvent) {
      const owner = new AbortController();
      visit = { input, owner };
      const expire = () => owner.abort();
      const listen = { capture: true, signal: owner.signal };
      for (const name of ['pointerdown', 'pointercancel', 'touchstart', 'touchmove', 'click', 'keyup', 'wheel', 'scroll', 'visibilitychange']) {
        doc.addEventListener(name, expire, listen);
      }
      doc.defaultView?.addEventListener('blur', expire, { signal: owner.signal });
      transfer.signal.addEventListener('abort', expire, { once: true, signal: owner.signal });
      owner.signal.addEventListener('abort', () => { visit = undefined; }, { once: true });
      doc.defaultView?.requestAnimationFrame(expire);
    }
    section.addEventListener('keydown', event => {
      guardLookupKey(event, root);
      visit?.owner.abort();
      const plain = !event.altKey && !event.ctrlKey && !event.metaKey;
      // WebKitGTK can report Shift+Tab as Unidentified with physical code Tab.
      const reverse = event.shiftKey && event.key === 'Unidentified' && event.code === 'Tab';
      if (plain && (event.key === 'Tab' || reverse) && !event.isComposing && !event.defaultPrevented &&
          event.target === doc.activeElement && event.target instanceof HTMLElement) expectTransfer(event);
    }, listenOnSection);
    section.addEventListener('pointerdown', event => {
      if (!event.button && event.isPrimary !== false && !event.defaultPrevented &&
          doc.activeElement instanceof HTMLTextAreaElement && sourceRead?.replacementView === viewIntent) {
        expectTransfer(event);
      }
    }, listenOnSection);
    section.addEventListener('focusin', event => {
      const input = visit?.input;
      visit?.owner.abort();
      const button = event.target;
      const direct = input && !input.defaultPrevented &&
        (input instanceof KeyboardEvent ? event.relatedTarget === input.target : button === input.target);
      if (direct && input instanceof KeyboardEvent) {
        if ((button instanceof HTMLInputElement || button instanceof HTMLSelectElement) && form.contains(button)) {
          revealPreparationField(button);
        } else if (button instanceof HTMLButtonElement &&
            (entry.contains(button) || history.contains(button) || button === reviewDraft || button === writingControl)) {
          revealPreparationButton(button);
        } else if (button instanceof HTMLTextAreaElement && button.dataset.materialFocus === 'excerpt') {
          revealPreparationField(button, sourceRead?.replacementView === viewIntent);
        }
      }
      // Next or Previous can be partly visible below the explanation. If it
      // disappears on release, this choice owns the new excerpt only once.
      if (direct && sourceRead?.replacementView === viewIntent && event.relatedTarget instanceof HTMLTextAreaElement &&
          section.contains(event.relatedTarget) && section.querySelector('[data-material-excerpt-wait]') &&
          button instanceof HTMLButtonElement && ['next-narrative', 'previous-narrative'].includes(button.dataset.materialFocus ?? '')) {
        const box = button.getBoundingClientRect(), height = doc.defaultView?.innerHeight ?? 0;
        if (box.height && box.bottom > 0 && box.top < height && !materialFocusFits(box, height)) {
          sourceRead.departure = { control: button, position: captureDocumentScroll(doc) };
        }
      }
    }, listenOnSection);
    return restored;
  }
  function readStandaloneLetter(read: LetterRead, original: MaterialOperation) {
    return bounded((async () => {
      const current = !options.checkDraftEntry || await options.checkDraftEntry().catch(() => false);
      return { current, letter: await read(structuredClone(context), structuredClone(original)) };
    })(), options.deadlineMs ?? 10_000).catch(reason => isLaterVersion(reason) ? { current: false, letter: null, later: true } : null);
  }

  async function openLetter(selectedReview: MaterialReview) {
    const root = host, read = options.readLetter;
    if (!root || !read || disposed || draftEditor || letterEditor || letterBusy || busy || checking || pending) return;
    const control = root.querySelector<HTMLButtonElement>('[data-material-focus="edit-letter"]');
    const feedback = root.querySelector<HTMLElement>('#campaign-letter-entry-status');
    if (!control || !feedback) return;
    const requestedView = ++viewIntent, ticket = ++letterTicket;
    const doc = root.ownerDocument, initialFocus = doc.activeElement;
    const position = captureDocumentScroll(doc), laterTextInteraction = textInteraction?.checkpoint();
    letterBusy = true;
    control.setAttribute('aria-disabled', 'true');
    feedback.textContent = 'Checking this cover letter…';
    const result = await readStandaloneLetter(read, selectedReview.operation);
    if (disposed || host !== root || ticket !== letterTicket || !root.isConnected) return;
    letterBusy = false;
    const currentControl = root.querySelector<HTMLButtonElement>('[data-material-focus="edit-letter"]');
    if (currentControl && !loading && !busy && !checking && !pending) currentControl.removeAttribute('aria-disabled');
    if (draftEditor || !review || !sameOperation(review.operation, selectedReview.operation)) return;
    const sameFocus = doc.activeElement === initialFocus || initialFocus === control && doc.activeElement === currentControl;
    const ownsView = requestedView === viewIntent && !writingVisit && doc.hasFocus() && sameFocus &&
      position.unchanged() && !laterTextInteraction?.();
    const currentFeedback = root.querySelector<HTMLElement>('#campaign-letter-entry-status');
    if (!currentFeedback) return;
    const letter = result?.letter, original = letter?.original;
    const known = knownLetter(selectedReview);
    const report = (message: string, history: boolean, fileUnconfirmed = false) => {
      letterFeedback = { operation: selectedReview.operation, message, history, fileUnconfirmed };
      currentFeedback.textContent = message;
      if (history && options.onLetterHistory && !root.querySelector('[data-material-focus="letter-history"]')) {
        currentFeedback.after(materialButton(doc, 'Document review history', 'letter-history', () => showLetterHistory(known)));
      }
      const version = root.querySelector('[data-material-original-file]');
      if (fileUnconfirmed && version && known.document) version.textContent = `Last confirmed file: ${materialFileIdentity(known.document)}`;
    };
    const exactOriginal = original?.draft?.request?.kind === 'letter' && validCurrentReview(original, null, undefined, true) &&
      sameMaterialReview(original, known);
    if (result && 'later' in result) {
      if (known.localLetter || selectedReview.localLetter) {
        // The letter leaves the screen first, then its line says why.
        withholdLocalLetter(root, known, ownsView);
        const line = root.querySelector(`[data-material-focus="open-${known.operation.operationId}"] ~ [data-letter-open-feedback], [data-local-read-unavailable]`);
        if (line) line.textContent = laterVersionWords;
      } else if (requestedView === viewIntent) report(laterVersionWords, false);
      return;
    }
    if ((known.localLetter || selectedReview.localLetter) && (!original || !exactOriginal ||
        (letter?.status !== 'editable' && letter?.status !== 'held') || !agreesWithLetterFile(original, firstLetterFile(known)))) {
      withholdLocalLetter(root, known, ownsView);
      return;
    }
    if (requestedView !== viewIntent) return;
    if (!letter || !original || !exactOriginal) {
      if (firstLetterFile(known) && reportUnconfirmedFile()) return;
      report('Editing is unavailable. The exact cover letter and its current sources could not be confirmed.', true, !!known.document);
      return;
    }
    if (!agreesWithLetterFile(original, firstLetterFile(known))) {
      if (reportUnconfirmedFile()) return;
      review = known;
      passiveReview = true;
      report('Editing is held. The original saved file could not be confirmed.', true, true);
      return;
    }
    function reportUnconfirmedFile() {
      const current = unconfirmedLetterFile(known);
      if (current === known) return false;
      review = current;
      passiveReview = true;
      const hold = letterFileHold(current, known.document, earlierRecordedFile(known));
      report(ownsView ? 'Editing is held. Check the original in Document review history.' : `Editing is held. ${hold}`, true, true);
      if (ownsView) render('edit-letter');
      return true;
    }
    if (original.localLetter) localReadRefusals.delete(operationKey(original.operation));
    rememberLetter(original);
    const fileHold = letterFileHold(original, known.document, earlierRecordedFile(known));
    if (fileHold) {
      review = structuredClone(original);
      passiveReview = true;
      report(ownsView ? 'Editing is held. Check the original in Document review history.' : `Editing is held. ${fileHold}`, true);
      if (ownsView) render('edit-letter');
      return;
    }
    if (original.document && !review.document) {
      review = structuredClone(original);
      passiveReview = true;
      const save = root.querySelector('[data-material-focus="save"]');
      save?.setAttribute('aria-disabled', 'true');
      const version = doc.createElement('p');
      version.dataset.materialOriginalFile = '';
      version.textContent = `Saved version: ${original.document.fileVersionId}`;
      (save ?? currentFeedback).after(version);
    }
    const revision = letter.draftRevision;
    const editable = letter.status === 'editable' && result?.current === true &&
      (revision === undefined || validLetterRevision(revision, original.operation));
    if (!ownsView) {
      if (editable) {
        report('The cover letter was checked. Choose Edit letter to continue.', false);
      } else {
        report('Editing is held. The original opportunity or its source could not be confirmed.', true);
      }
      return;
    }
    letterFeedback = null;
    review = structuredClone(original);
    if (editable && original.letterFileCustody?.status === 'verified') confirmedOriginal = review;
    passiveReview ||= !editable || !!original.document;
    const recovery = options.letterRecovery?.(structuredClone(original.operation));
    const earlierLetters = editable && revision === undefined && recovery && options.saveLetterDraft &&
      (original.state === 'reviewed' || original.state === 'saved') ? options.earlierLetters?.(structuredClone(original)) : undefined;
    const target = structuredClone(original);
    const sameVisit = () => !disposed && host === root && root.isConnected && ticket === letterTicket &&
      !!letterEditor && !draftEditor && !busy && !checking && !pending;
    const checkEmptyLetter = earlierLetters && recovery && (async () => {
      if (!sameVisit()) return false;
      const fresh = await readStandaloneLetter(read, target.operation);
      const current = fresh?.letter;
      if (!sameVisit() || fresh?.current !== true || current?.status !== 'editable' || current.draftRevision !== undefined) return false;
      const found = current.original;
      // The immutable attribution excludes file state. Do not copy into a
      // changed or unconfirmed destination even if its wording still matches.
      if (!validCurrentReview(found, null, undefined, true) || !sameMaterialReview(found, target) ||
          found.state !== target.state || !same(found.document, target.document) ||
          !same(found.letterFileCustody, target.letterFileCustody) ||
          !agreesWithLetterFile(found, firstLetterFile(target)) ||
          letterFileHold(found, target.document, earlierRecordedFile(target))) return false;
      const history = await bounded(recovery.history(null), options.deadlineMs ?? 10_000).catch(() => null);
      return sameVisit() && !!history && history !== 'later_version' && history.saves.length === 0 && history.nextBefore === null;
    });
    letterEditor = mountCampaignLetterEditor(root, {
      original: review, editable, goalTitle: options.goalTitle,
      revision, makeRequestId: options.makeId ?? newGoalId, appStatus: options.appStatus,
      writingPreferences: editable && context.campaignId && !context.pantaContextId && options.onWritingCareerProfile
        ? options.writingPreferences : undefined,
      file: options.letterFile?.(original),
      recovery, earlierLetters, checkEmptyLetter,
      workspace: options.cvDraftWorkspace,
      contactDetails: options.contactDetails,
      save: options.saveLetterDraft && (input => options.saveLetterDraft!(structuredClone(context), original.operation, input)),
      onHistory: options.onLetterHistory && (() => showLetterHistory(original)),
      onBack() {
        const editor = letterEditor;
        letterEditor = null;
        render(review?.draft.request.kind === 'letter' ? 'edit-letter' : 'heading', true);
        editor?.dispose();
      },
    });
  }
  async function probeDraft(explicit = false, initial = false) {
    const drafts = options.cvDrafts;
    if (!drafts || disposed || draftEditor || draftBusy) return;
    const ticket = ++draftTicket, previous = savedDraft;
    const returning = !explicit && returnedFile;
    draftBusy = true;
    if (returning) returning.checkingDraft = true;
    if (explicit) render();
    const result = await drafts.read(context);
    while (!disposed && ticket === draftTicket && (initial || returning && returning === returnedFile)) {
      const release = deferSavedPage();
      if (!release) break;
      await release;
    }
    if (disposed || ticket !== draftTicket) return;
    draftBusy = false;
    if (returning) returning.checkingDraft = false;
    draftReadUnavailable = !result.ok || (result.value !== null && !validDraftView(result.value, context, draftReviewIsValid));
    draftSourceUnverified = (!result.ok && result.reason === 'original_source_unavailable') ||
      (result.ok && !!result.value?.review?.draft?.sectionMembership && draftReadUnavailable);
    if (result.ok && !draftReadUnavailable && savedDraft === previous) savedDraft = result.value;
    const feedback = draftSourceUnverified ? 'Original source could not be verified. Check the saved draft again.'
      : !result.ok && isLaterVersion(result.reason) ? laterVersionWords
      : draftReadUnavailable ? 'The saved CV draft is unavailable. Try checking again.'
      : savedDraft ? 'The saved CV draft is available.' : 'There is no saved CV draft for this selection.';
    // The return from the editor keeps the page, so its words are said again here.
    if (returning) sayDraftAgain?.();
    const origin = host?.ownerDocument.activeElement as HTMLElement | null;
    // A draft lookup is independent of the text being entered below it.
    // Replacing an active field can commit an unfinished composition.
    const entry = host?.querySelector<HTMLElement>('[data-material-draft-entry]');
    if (writingVisit && host && entry) {
      if (returning) returning.draftFailure = draftReadUnavailable ? feedback : undefined;
      showDraftLookup(entry);
      draftEntry(host);
      return;
    }
    if (returning) {
      // Only the availability of Open has changed. Keep Find, its selection,
      // any in-flight catalogue read and the preparation fields connected.
      if (!host || !entry || !host.isConnected || draftEditor || letterEditor || returnedFile !== returning) return;
      const open = entry.querySelector<HTMLButtonElement>('[data-material-focus="open-cv-draft"]');
      const find = entry.querySelector<HTMLButtonElement>('[data-material-focus="find-export"]');
      const fallback = open && open === origin && !savedDraft && entry.ownerDocument.hasFocus() ? find : null;
      const keepVisible = origin && host.contains(origin) ? visibleMaterialFocus(origin) : undefined;
      returning.draftFailure = draftReadUnavailable ? feedback : undefined;
      if (!savedDraft) {
        entry.querySelector('#' + choicesId + '-checking-draft')?.remove();
        open?.remove();
      }
      draftEntry(host);
      fallback?.focus({ preventScroll: true });
      if (origin) keepVisible?.(fallback ?? origin);
      return;
    }
    if (host && entry && (origin instanceof HTMLInputElement || origin instanceof HTMLSelectElement ||
        origin instanceof HTMLTextAreaElement) && host.contains(origin)) {
      const keepVisible = visibleMaterialFocus(origin);
      showDraftLookup(entry);
      draftEntry(host);
      if (explicit) {
        const status = entry.ownerDocument.createElement('p');
        status.textContent = feedback;
        entry.append(status);
      }
      keepVisible?.(origin);
      return;
    }
    if (explicit) say(feedback);
    const focused = explicit && host?.ownerDocument.hasFocus() && origin?.dataset.materialFocus === 'read-cv-draft' && host.contains(origin);
    render(focused && !draftReadUnavailable ? savedDraft ? 'open-cv-draft' : 'heading' : undefined, false, undefined, initial);
  }

  async function openDraft(selectedReview?: MaterialReview) {
    const drafts = options.cvDrafts, root = host;
    if (!drafts || !root || disposed || draftEditor || draftBusy || busy || checking || selectedReview && savedDraft) return;
    const ticket = ++draftTicket, existing = savedDraft, requestedView = viewIntent;
    const doc = root.ownerDocument;
    const action = selectedReview ? 'take-over-cv' : 'open-cv-draft';
    const initialFocus = doc.activeElement;
    const laterTextInteraction = textInteraction?.checkpoint();
    const priorFeedback = root.querySelector(`#${draftEntryFeedbackId}`);
    if (priorFeedback) {
      const position = captureDocumentScroll(doc);
      priorFeedback.remove();
      root.querySelectorAll(`[aria-describedby="${draftEntryFeedbackId}"]`).forEach(control => control.removeAttribute('aria-describedby'));
      position.restore();
    }
    draftBusy = true; draftEntry(root);
    const scroll = captureDocumentScroll(doc);
    const result = selectedReview ? await drafts.takeover(context, selectedReview.operation)
      : await drafts.read(context, existing?.binding.draftId);
    if (disposed || ticket !== draftTicket || host !== root || !root.isConnected) return;
    const current = !result.ok || !result.value || !options.checkDraftEntry ||
      await options.checkDraftEntry().catch(() => false);
    if (disposed || ticket !== draftTicket || host !== root || !root.isConnected) return;
    draftBusy = false;
    const ownsAction = !writingVisit && doc.hasFocus() && doc.activeElement === initialFocus && !laterTextInteraction?.() &&
      requestedView === viewIntent &&
      (!selectedReview || review !== null && exactOperation(review.operation, selectedReview.operation));
    const ownsView = ownsAction && scroll.unchanged();
    const feedbackControl = ownsAction && initialFocus instanceof HTMLButtonElement && root.contains(initialFocus) &&
      initialFocus.dataset.materialFocus === action ? initialFocus : null;
    const laterScroll = ownsView ? undefined : captureDocumentScroll(doc);
    if (!current || !result.ok || !result.value || !validDraftView(result.value, context, draftReviewIsValid, existing?.binding) ||
        (selectedReview && !exactOperation(result.value.root, selectedReview.operation))) {
      const refusal = current && !result.ok && isLaterVersion(result.reason) ? laterVersionWords
        : current && !result.ok && result.reason === 'original_source_unavailable' ? 'Original source could not be verified. Check the saved draft again.' : current ? 'The CV draft could not be opened. Check the saved draft or review its current sources.'
        : 'This saved Panta vacancy has changed or cannot be checked. Return to the shortlist or open Document review history.';
      if (ownsView) {
        say(refusal);
        render();
      } else {
        draftEntry(root);
        if (feedbackControl) reportDraftEntry(feedbackControl, refusal);
        laterScroll?.restore();
      }
      return;
    }
    if (!ownsView) {
      savedDraft ??= result.value;
      const open = draftEntry(root);
      if (feedbackControl) reportDraftEntry(feedbackControl,
        'The saved CV draft is ready. Choose Open saved CV draft to continue.', open);
      laterScroll?.restore();
      return;
    }
    savedDraft = result.value;
    draftEditor = mountCampaignCvDraft(root, {
      initial: savedDraft, focusOnMount: feedbackControl !== null, service: drafts, makeId: options.makeId ?? newGoalId,
      receipts: options.cvReceipts, contactDetails: options.contactDetails,
      onGraphicalHistory: options.onGraphicalHistory && (file => {
        if (!disposed && host === root && root.isConnected && draftEditor && ticket === draftTicket &&
            file.goalId === context.selection.goalId && uuid(file.requestId) &&
            (file.reviewDigest === null || hash(file.reviewDigest))) options.onGraphicalHistory?.(structuredClone(file));
      }),
      announce: options.announce, appStatus: options.appStatus, appStatusPublication: options.appStatusPublication, workspace: options.cvDraftWorkspace, correctSource: options.correctSource, reviewIsValid: draftReviewIsValid, documentIsValid: validDocument,
      async readEarlierSection(operation) {
        const goalId = context.selection.goalId;
        const page = await bounded(service.list(goalId, null, operation.operationId), options.deadlineMs ?? 10_000);
        if (page.outcome !== 'available' || page.value.nextBefore !== null || page.value.reviews.length !== 1) return;
        const value = page.value.reviews[0];
        return sameOperation(value?.operation, operation) && validHistoricalMaterial(value, goalId) &&
          value.draft.request.kind === 'cv' ? value : undefined;
      },
      async verifyRestoreSources(original) {
        const current = await bounded(service.facts(), options.deadlineMs ?? 10_000);
        if (current.outcome !== 'available' || !Array.isArray(current.value)) return false;
        const byId = new Map(current.value.map(fact => [fact?.id, fact]));
        return byId.size === current.value.length && original.draft.facts.every(fact => same(byId.get(fact.id), fact));
      },
      onBack() {
        const receipt = draftEditor?.confirmedFileReceipt();
        if (receipt && receipts) {
          returnedFile = { operation: receipt.revision, document: receipt.document, notice: '' };
        }
        draftEditor?.dispose(); draftEditor = null;
        void probeDraft(); render('open-cv-draft', true);
      },
    });
  }
  type ReviewPage = Available<{ reviews: MaterialReview[]; nextBefore: string | null; held?: string[]; heldLocal?: UnavailableLocalLetterReview[]; unreadable?: UnreadableReview[] }>;
  async function savedReviews(before: string | null): Promise<ReviewPage> {
    if (service.catalogue) {
      // The adapter validates every raw position, including the cursor, before this projection.
      const page = await service.catalogue(context.selection.goalId, before);
      if (page.outcome !== 'available') return page;
      const { items, nextBefore } = page.value;
      return { outcome: 'available', value: {
        reviews: items.flatMap(item => 'review' in item ? [item.review] : []), nextBefore,
        held: items.flatMap(item => 'unavailable' in item && 'root' in item.unavailable ? [item.unavailable.operation.operationId] : []),
        heldLocal: items.flatMap(item => 'unavailable' in item && 'kind' in item.unavailable ? [item.unavailable] : []),
        unreadable: items.flatMap(item => 'unreadable' in item ? [item.unreadable] : []),
      } };
    }
    const page = await service.list(context.selection.goalId, before);
    if (page.outcome !== 'available') return page;
    const { reviews, nextBefore } = page.value;
    if (!Array.isArray(reviews) || reviews.length > 20 || (nextBefore !== null &&
        (!uuid(nextBefore) || nextBefore === before || reviews.length !== 20 || reviews.at(-1)?.operation?.operationId !== nextBefore))) {
      return { outcome: 'unavailable' };
    }
    return page;
  }

  function applyReviews(page: Extract<ReviewPage, { outcome: 'available' }>['value'], append: boolean) {
    const next = append ? [...reviews] : [];
    if (!append) { heldFiles.clear(); heldLocalLetters.clear(); unreadableReviews.clear(); }
    for (const unread of page.unreadable ?? []) {
      const id = unread.operationId;
      unreadableReviews.set(id, unread);
      receipts?.hold(id);
      if (review?.operation.operationId === id && review.draft.request.kind === 'letter') {
        if (review.localLetter) clearLocalPreview();
        else { review = null; clearLocalSources(); }
      }
      for (const [key, known] of knownLetterFiles) if (known.operation.operationId === id) knownLetterFiles.delete(key);
    }
    for (const held of page.heldLocal ?? []) {
      const id = held.operation.operationId;
      heldLocalLetters.set(id, held);
      if (review?.operation.operationId === id) {
        if (review.localLetter) clearLocalPreview();
        else { review = null; clearLocalSources(); }
      }
      for (const [key, known] of knownLetterFiles) if (known.operation.operationId === id) knownLetterFiles.delete(key);
    }
    for (const id of page.held ?? []) receipts?.hold(id);
    for (const row of page.reviews) {
      const id = row?.operation?.operationId;
      if (preparationNotice && !hasPreparation && (row.state !== 'saved' || row.draft.request.kind !== 'cv')) {
        receipts?.hold(id);
        continue;
      }
      if (!validListedReview(row)) {
        receipts?.hold(id);
        const prior = reviews.find(old => old.operation.operationId === id);
        if (prior && receipts?.last(id) && !append) next.push(prior);
        continue;
      }
      if (receipts && !receipts.observe(row)) {
        heldFiles.add(id);
      } else if (row.document && row.draft.request.kind === 'cv') {
        if (fileRefusal?.id === id && fileRefusal.message === message) {
          fileRefusal = undefined;
          message = 'The original CV receipt is available.';
        }
        if (review && sameMaterialReview(row, review)) review = structuredClone(row);
      }
      if (!next.some(old => old.operation.operationId === id)) next.push(structuredClone(rememberLetter(row)));
    }
    reviews = next;
    reviewCursor = page.nextBefore;
  }

  function deferSavedPage() {
    if (!host || draftEditor || letterEditor || writingVisit) return;
    // A returning draft and a catalogue page can finish in either order.
    // Wait on the same live selection and show one quiet instruction.
    if (retainedPageSelection) return retainedPageSelection.released;
    const prompt = host.ownerDocument.createElement('span');
    const selection = textInteraction?.waitForRelease(prompt);
    if (!selection) return;
    retainedPageSelection = selection;
    host.append(prompt);
    selection.controller.signal.addEventListener('abort', () => {
      prompt.remove();
      if (retainedPageSelection === selection) retainedPageSelection = undefined;
    }, { once: true });
    return selection.released;
  }

  async function loadSource<T>(read: () => Promise<Available<T>>): Promise<Available<T>> {
    try { return await bounded(read(), options.deadlineMs ?? 10_000); }
    catch { return { outcome: 'unavailable' }; }
  }

  function retireSourceRead() {
    if (!sourceRead) return;
    if (sourceRead.ticket === epoch) {
      epoch++;
      busy = false; loading = false;
    }
    sourceRead.lifetime.abort();
    sourceRead = undefined;
    retainedPageSelection?.controller.abort();
  }

  // Textarea selections have their own endpoints. A document range alone
  // does not detect Shift+Arrow, a pointer selection or a field being copied.
  function waitForExcerpt(root: HTMLElement, signal: AbortSignal, replacementView?: number) {
    const doc = root.ownerDocument, field = doc.activeElement;
    if (!(field instanceof HTMLTextAreaElement) || !root.contains(field)) return;
    // GTK may deliver the first input event only when it commits a character.
    // The existing field remains its target until an edit or a clear release.
    const replacing = () => replacementView === viewIntent && sourceRead?.compositionEnded !== field;
    const reading = () => replacing() || sourceRead?.composing === field || field.selectionStart !== field.selectionEnd;
    if (!reading()) return;
    if (replacing() && !root.querySelector('[data-material-excerpt-wait]')) {
      const notice = doc.createElement('p');
      notice.dataset.materialExcerptWait = '';
      notice.textContent = excerptWait;
      field.labels[0].after(notice);
    }
    return new Promise<void>(resolve => {
      const owner = new AbortController();
      const release = () => {
        owner.abort(); signal.removeEventListener('abort', release); resolve();
      };
      const check = () => {
        if (doc.activeElement !== field || !reading()) release();
      };
      signal.addEventListener('abort', release, { once: true });
      doc.addEventListener('selectionchange', check, { signal: owner.signal });
      field.addEventListener('selectionchange', check, { signal: owner.signal });
      field.addEventListener('select', check, { signal: owner.signal });
      field.addEventListener('input', check, { signal: owner.signal });
      field.addEventListener('compositionend', check, { signal: owner.signal });
      function transferred(event: FocusEvent) {
        const next = event.target, win = doc.defaultView;
        if (win && next instanceof HTMLElement && root.contains(next)) {
          const box = next.getBoundingClientRect();
          if (box.height && !materialFocusFits(box, win.innerHeight)) {
            // Let the browser finish the incoming Tab scroll. Measure the
            // latest owner and position once, immediately before publication.
            const frame = win.requestAnimationFrame(release);
            owner.signal.addEventListener('abort', () => win.cancelAnimationFrame(frame), { once: true });
            return;
          }
        }
        release();
      }
      field.addEventListener('blur', event => {
        // WebKit can resume the pending read while focus is still passing
        // through the body. Wait for the real destination before redrawing.
        if (event.relatedTarget instanceof Element && event.relatedTarget.isConnected && doc.activeElement === doc.body) {
          doc.addEventListener('focusin', transferred, { once: true, signal: owner.signal });
        } else release();
      }, { signal: owner.signal });
    });
  }

  // A read can still supply a valid page after the initiating action has
  // lost speech and navigation ownership. A dismissed view gets neither.
  function beginSourceRead(key: string, mayReplace = false, initial = false) {
    retireSourceRead();
    const ticket = ++epoch, view = viewIntent, root = host!, doc = root.ownerDocument;
    const lifetime = new AbortController(), { signal } = lifetime;
    sourceRead = { ticket, lifetime, replacementView: mayReplace ? view : undefined };
    const refresh = key === 'refresh' || !key;
    if (refresh) { loading = true; sourcesAvailable = false; }
    else busy = true;
    sourceFeedback = undefined;
    const finding = key === 'find-export' || key === 'more-reviews' && !!returnedFile?.next;
    const owner = doc.activeElement;
    // The longer busy description can push Find below the viewport. Reveal
    // both before measuring the reader's position, even while Enter is held.
    const reveal = finding && owner instanceof HTMLElement && root.contains(owner) && owner.dataset.materialFocus === key;
    render(reveal ? key : undefined, false, undefined, initial);
    const focus = watchDocumentRecoveryFocus(root, `[data-material-focus="${key}"]`);
    let later = false;
    const retireDeparture = () => {
      if (sourceRead?.ticket === ticket) sourceRead.departure = undefined;
    };
    const changed = (event: Event) => {
      if (repeatedLookup.has(event)) return;
      later = true;
      retireDeparture();
      if (sourceRead?.ticket === ticket && event.target === sourceRead.compositionEnded &&
          event.type !== 'input') sourceRead.compositionEnded = undefined;
    };
    for (const event of ['focusin', 'pointerdown', 'keydown', 'input', 'compositionstart', 'wheel', 'visibilitychange']) {
      doc.addEventListener(event, changed, { signal, capture: true });
    }
    doc.defaultView?.addEventListener('blur', changed, { signal });
    if (finding) {
      const position = captureDocumentScroll(doc);
      for (const event of ['copy', 'touchstart', 'touchmove']) doc.addEventListener(event, changed, { signal, capture: true });
      doc.addEventListener('selectionchange', event => {
        if (event.target !== doc || !doc.getSelection()?.isCollapsed) changed(event);
      }, { signal, capture: true });
      doc.addEventListener('scroll', event => {
        if (event.target !== doc || !position.unchanged()) changed(event);
      }, { signal, capture: true });
    }
    if (mayReplace) {
      doc.addEventListener('scroll', retireDeparture, { signal, capture: true });
      doc.addEventListener('pointercancel', retireDeparture, { signal, capture: true });
      doc.addEventListener('selectionchange', () => {
        if (!doc.getSelection()?.isCollapsed) retireDeparture();
      }, { signal });
    }
    const current = () => !disposed && ticket === epoch && !signal.aborted && host === root;
    async function settle(apply: (owned: boolean) => { text: string; destination?: string }, replacesExcerpt = false) {
      while (current() && root.isConnected && !draftEditor && !letterEditor && !writingVisit) {
        const release = deferSavedPage() ?? waitForExcerpt(root, signal, replacesExcerpt ? view : undefined);
        if (!release) break;
        later = true;
        await release;
      }
      const departure = sourceRead?.ticket === ticket && sourceRead.departure;
      const recover = departure && replacesExcerpt && view === viewIntent &&
        departure.control === doc.activeElement && departure.position.unchanged();
      lifetime.abort();
      if (sourceRead?.ticket === ticket) {
        sourceRead = undefined;
        if (refresh) loading = false;
      }
      if (disposed || ticket !== epoch || host !== root) return;
      if (!refresh) busy = false;
      if (!root.isConnected || draftEditor || letterEditor) return;
      const owned = !writingVisit && !later && !doc.hidden && view === viewIntent && focus.unchanged();
      const { text, destination } = apply(owned);
      if (text) sourceFeedback = { text, history: refresh || key === 'more-reviews' };
      const restored = render(destination, false, owned ? undefined : 'page', initial);
      if (recover && restored instanceof HTMLTextAreaElement && restored.dataset.materialFocus === 'excerpt') {
        revealPreparationField(restored);
      }
      if (!owned || !text || disposed || ticket !== epoch || host !== root || !root.isConnected ||
          !doc.hasFocus() || doc.activeElement !== restored || restored.closest('[hidden], [inert]')) return;
      // Focusing a long excerpt can reveal its caret alone. Include its
      // label when both fit, without moving the caret or scrolling the field.
      if (destination === 'excerpt' && restored instanceof HTMLTextAreaElement) {
        revealSavedCvControl(restored, restored.labels[0] ?? restored);
      }
      if (options.announce) options.announce(text);
      else {
        const status = doc.createElement('span');
        status.className = 'visually-hidden'; status.setAttribute('role', 'status');
        status.dataset.materialSourceAnnouncement = '';
        root.append(status); status.textContent = text;
      }
    }
    return { current, settle, view };
  }

  function checkOriginals(page: Extract<ReviewPage, { outcome: 'available' }>['value']) {
    for (const id of page.held ?? []) receipts?.hold(id);
    for (const unread of page.unreadable ?? []) receipts?.hold(unread.operationId);
    for (const row of page.reviews) receipts?.checkOriginal(row.operation.operationId, row);
  }

  function applySources(page: NonNullable<ReturnType<typeof preparationPage>>, append: boolean) {
    narratives = append ? narratives.concat(page.narratives) : page.narratives;
    cursor = page.cursor;
    sourceRecords = cursor ? page.records : undefined;
  }

  async function load(explicit = false) {
    if (returnedFile) { returnedFile.next = undefined; returnedFile.notice = ''; }
    const read = beginSourceRead(explicit ? 'refresh' : '', false, !explicit);
    // Preserve independent deadlines and the verified historical catalogue
    // when an unrelated preparation source rejects or times out.
    const [f, d, h] = await Promise.all([
      loadSource(() => service.facts()), loadSource(() => service.documents(null)), loadSource(() => savedReviews(null)),
    ]);
    if (read.current() && receipts) {
      if (h.outcome === 'available') checkOriginals(h.value);
      else {
        for (const row of reviews) receipts.hold(row.operation.operationId);
        if (review) receipts.hold(review.operation.operationId);
      }
    }
    await read.settle(() => {
      const factsReady = f.outcome === 'available' && Array.isArray(f.value) && f.value.every(item => parseFact(item)) &&
        new Set(f.value.map(item => item.id)).size === f.value.length;
      const sources = d.outcome === 'available' ? preparationPage(d.value) : undefined;
      const later = h.outcome === 'unavailable' && !!h.later;
      if (receipts && (!factsReady || !sources)) {
        const missing = factsReady ? 'Saved narratives' : sources ? 'Confirmed facts' : 'Confirmed facts and saved narratives';
        const available = h.outcome === 'available' ? 'You can still check available saved CVs.' : later ? laterVersionWords : 'Saved drafts could not be loaded.';
        preparationNotice = `${missing} are unavailable. ${available} Choose Refresh saved drafts to try again.`;
        if (h.outcome === 'available' && !hasPreparation) applyReviews(h.value, false);
        else if (h.outcome === 'available') {
          // A partial refresh cannot displace an independently prepared page.
          for (const row of h.value.reviews) {
            const id = row.operation.operationId;
            if (!receipts.last(id)) continue;
            if (row.state === 'saved' && row.draft.request.kind === 'cv' && validListedReview(row)) rememberSavedCv(row);
            else receipts.hold(id);
          }
        }
        return { text: preparationNotice };
      }
      preparationNotice = '';
      const unavailable = { text: 'Confirmed facts or saved sources could not be loaded. Choose Refresh saved drafts to try again.' };
      if (!factsReady) return unavailable;
      facts = structuredClone(f.value);
      let result = explicit ? 'Saved drafts and sources refreshed.' : '';
      if (!pending && !passiveReview && review?.state === 'reviewed' && !validCurrentReview(review, facts)) {
        review = null;
        message = '';
        result = 'A fact in this draft has changed. Choose the current facts and review the draft again.';
      }
      if (!sources || h.outcome !== 'available') return later ? { text: laterVersionWords } : unavailable;
      for (const [id, choice] of selected) {
        const latest = facts.find(fact => fact.id === id);
        if (!latest || latest.revision !== choice.revision || latest.contribution !== choice.wording) selected.delete(id);
      }
      applySources(sources, false);
      applyReviews(h.value, false);
      hasPreparation = true; sourcesAvailable = true;
      return { text: result };
    });
  }

  function exportDestination(file: NonNullable<typeof returnedFile>, owned: boolean) {
    const id = file.operation.operationId;
    const match = reviews.find(item => item.operation.operationId === id);
    file.next = undefined;
    let destination = 'find-export';
    if (match && !fileHeld(id) && exactOperation(file.operation, match.operation) &&
        same(file.document, match.document) && receipts?.select(match, 'material_receipt')) {
      file.notice = '';
      destination = 'open-' + id;
    } else if (!match && reviewCursor && id < reviewCursor) {
      file.next = reviewCursor;
      file.notice = 'Check older drafts for this export.';
      destination = 'more-reviews';
    } else {
      file.notice = 'Unconfirmed. Check the list again or open Document review history.';
    }
    return { text: '', destination: owned ? destination : undefined };
  }

  async function findExport(file: NonNullable<typeof returnedFile>) {
    if (busy || loading || checking || pending || awaitingReview || (draftBusy && !file.checkingDraft) || draftEditor || letterEditor) return;
    file.notice = 'Checking saved drafts…';
    file.next = undefined;
    const read = beginSourceRead('find-export');
    // Read the real list without replacing the facts or narrative in progress.
    const result = await loadSource(() => savedReviews(null));
    if (read.current() && result.outcome === 'available') checkOriginals(result.value);
    await read.settle(owned => {
      if (result.outcome !== 'available') {
        file.notice = result.later ? laterVersionWords : 'Saved drafts could not be checked. Try again.';
        return { text: '', destination: owned ? 'find-export' : undefined };
      }
      applyReviews(result.value, false);
      return exportDestination(file, owned);
    });
  }

  async function moreReviews() {
    if (!reviewCursor || busy || loading || pending) return;
    const before = reviewCursor, read = beginSourceRead('more-reviews');
    const result = await loadSource(() => savedReviews(before));
    if (read.current() && result.outcome === 'available') checkOriginals(result.value);
    await read.settle(owned => {
      if (result.outcome !== 'available') return { text: result.later ? laterVersionWords : 'More saved drafts are unavailable. Choose Load more saved drafts to try again.' };
      applyReviews(result.value, true);
      if (returnedFile?.next === before) return exportDestination(returnedFile, owned);
      return { text: result.value.reviews.length ? 'More saved drafts loaded.' : 'No additional saved drafts are available on this page.',
        destination: owned && !reviewCursor ? 'history-heading' : undefined };
    });
  }

  async function more() {
    if (!cursor || busy || loading || pending) return;
    const before = cursor, read = beginSourceRead('more');
    const result = await loadSource(() => service.documents(before));
    await read.settle(owned => {
      const sources = result.outcome === 'available' ? preparationPage(result.value, sourceRecords) : undefined;
      if (!sources) return { text: 'More sources are unavailable. Choose Load more sources to try again.' };
      applySources(sources, true);
      return { text: sources.narratives.length ? 'More sources loaded.' : 'No additional narrative sources are available on this page.',
        destination: owned && !cursor ? 'sources-heading' : undefined };
    });
  }

  async function readNarrative(item: SavedDocument, offset: number, key: string) {
    if (busy || loading || pending) return;
    const read = beginSourceRead(key, !!narrative && (narrative.fileVersionId !== item.fileVersionId ||
      narrative.contentDigest !== item.contentDigest || narrativeOffset !== offset || narrative.excerpt !== narrativePage));
    const result = await loadSource(() => service.narrative(item.fileVersionId, item.contentDigest, offset));
    const part = result.outcome === 'available' ? result.value : null;
    const valid = part && part.fileVersionId === item.fileVersionId && part.contentDigest === item.contentDigest &&
      part.offset === offset && narrativePageText(part.text) && (part.nextOffset === null ||
        (Number.isSafeInteger(part.nextOffset) && part.nextOffset > offset && part.nextOffset === offset + [...part.text].length));
    const replacesExcerpt = !!(valid && narrative && (narrative.fileVersionId !== part.fileVersionId ||
      narrative.contentDigest !== part.contentDigest || narrativeOffset !== offset || narrative.excerpt !== part.text));
    await read.settle(owned => {
      if (read.view !== viewIntent) return { text: '' };
      if (!valid) {
        const retry = key === 'next-narrative' ? 'Next part' : key === 'previous-narrative' ? 'Previous part' : 'Read this narrative';
        return { text: `${item.filename} · This narrative is unavailable. Choose ${retry} to try again.` };
      }
      narrativePage = part.text; narrativeOffset = offset; narrativeNext = part.nextOffset;
      selectedPassage = null; editedExcerpt = false;
      narrative = { fileVersionId: item.fileVersionId, contentDigest: item.contentDigest, excerpt: part.text };
      if (review && !awaitingReview) message = '';
      review = null;
      return { text: `${item.filename} · Review the selected narrative excerpt.`, destination: owned ? 'excerpt' : undefined };
    }, replacesExcerpt);
  }
  async function readReviewMembership(item: MaterialReview) {
    if (!options.cvDrafts || item.draft.request.kind !== 'cv') return { status: 'nonmember' as const };
    const result = await options.cvDrafts.read(context, undefined, structuredClone(item.operation));
    if (!result.ok || (result.value && (!validDraftView(result.value, context, draftReviewIsValid) ||
        !same(result.value.binding.scope, bindingForReview(item))))) return { status: 'unavailable' as const };
    return result.value ? { status: 'member' as const, draft: result.value } : { status: 'nonmember' as const };
  }

  function rememberSavedCv(item: MaterialReview) {
    if (!receipts || item.draft.request.kind !== 'cv' || !item.document) return;
    const id = item.operation.operationId;
    if (!receipts.observe(item)) {
      heldFiles.add(id);
      return;
    }
    heldFiles.delete(id);
    reviews = reviews.map(old => old.operation.operationId === id ? structuredClone(item) : old);
  }

  function showReview(item: MaterialReview, membership: { status: typeof reviewMembership; draft?: DraftView },
    focus: 'review-heading' | 'preserve' | 'inspect-file' = 'review-heading', verifiedCv = false) {
    rememberSavedCv(item);
    review = structuredClone(rememberLetter(item));
    confirmedOriginal = verifiedCv ? review : null;
    letterFeedback = null;
    reviewMembership = membership.status;
    passiveReview = membership.status !== 'nonmember';
    if (membership.draft) savedDraft = membership.draft;
    if (review.state === 'save_pending' && !passiveReview) pending = review;
    say(item.document && item.draft.request.kind === 'cv' ? 'Showing the saved CV and its original sources.' :
      membership.status === 'unavailable' ? 'Saved CV draft status could not be checked. Reopen this review to try again.'
      : pending ? 'This save is not confirmed. Check this same save.' : 'Review the text and sources before saving.');
    if (focus === 'preserve') render(undefined, false, 'preserve');
    else render(focus);
  }

  async function checkLocalDirection() {
    if (!localReady() || !service.checkLocalLetter) return;
    let attempt = localChoice();
    if (!attempt) {
      attempt = { request: { ...request(), operationId: (options.makeId ?? newGoalId)() }, checking: false, message: '' };
      localAttempt = attempt;
    }
    if (attempt.checking) return;
    attempt.expected = undefined; attempt.checking = true; attempt.message = 'Checking the protected local writing direction…';
    render(undefined,false,'preserve');
    const chosen = attempt;
    let answer: Awaited<ReturnType<NonNullable<MaterialService['checkLocalLetter']>>>;
    try { answer = await bounded(service.checkLocalLetter(structuredClone(chosen.request)), options.deadlineMs ?? 10_000); }
    catch { answer = { outcome: 'unavailable' }; }
    if (disposed || localAttempt !== chosen || !host || writingVisit || !sameLocalChoice(chosen.request)) return;
    chosen.checking = false;
    if (answer.outcome === 'available' && localLetterExpected(answer.value, chosen.request)) {
      chosen.expected = structuredClone(answer.value);
      chosen.message = 'Local direction checked. Review the choice before composing.';
    } else if (answer.outcome === 'too_long') chosen.message = localTooLong;
    else if (answer.outcome === 'contact_unreadable') chosen.message = preparationUnreadableWords;
    else chosen.message = 'Local writing could not be verified. Check again when you are ready.';
    render(undefined,false,'preserve');
  }

  async function createLocalLetter(attempt: NonNullable<typeof localAttempt>) {
    if (!localReady() || localAttempt !== attempt || !attempt.expected || !sameLocalChoice(attempt.request)) return;
    const input = structuredClone(attempt.request), expected = structuredClone(attempt.expected);
    invalidateLocalChoice();
    awaitingReview = input; awaitingLocal = expected;
    await prepareLocalLetter(false);
  }

  function agreesWithLocalChoice(item: MaterialReview, input: MaterialRequest, expected: LocalLetterExpected, currentFacts: Fact[] | null) {
    if (!validCurrentReview(item, currentFacts, input) || item.localLetter?.letter.version !== expected.intent.version ||
        !same(item.localLetter.direction, expected.direction)) return false;
    const listed = reviews.find(review => review.operation.operationId === input.operationId) ??
      [...knownLetterFiles.values(), ...recordedLetterReviews.values()].find(review => review.operation.operationId === input.operationId);
    if (listed && (!sameMaterialReview(item, knownLetter(listed)) || !agreesWithLetterFile(item, firstLetterFile(listed)))) return false;
    const held = heldLocalLetters.get(item.operation.operationId);
    return !held || (sameOperation(item.operation, held.operation) && item.contentDigest === held.contentDigest);
  }

  function finishLocalPreparation(item: MaterialReview, passive: boolean, ownsFocus: boolean) {
    awaitingReview = null; awaitingLocal = null;
    localRetryAllowed = false;
    if (!passive) {
      showReview(item, { status: 'nonmember' }, ownsFocus ? 'review-heading' : 'preserve');
      return;
    }
    review = structuredClone(rememberLetter(item));
    reviewMembership = 'nonmember'; passiveReview = true; letterFeedback = null;
    localReadRefusals.delete(operationKey(item.operation));
    say('The recorded local letter is shown with its original sources.' +
      (review.state === 'reviewed' ? ' Review it again before saving.' : ''));
    render(ownsFocus ? 'review-heading' : undefined, false, ownsFocus ? undefined : 'preserve');
  }

  async function prepareLocalLetter(retry: boolean) {
    const input = awaitingReview, expected = awaitingLocal;
    if (!input || !expected || !service.prepareLocalLetter || busy || checking || loading ||
        retry && (!localRetryAllowed || !sameLocalChoice(input))) return;
    const ticket = ++epoch, view = viewIntent;
    const initiatingControl = host?.ownerDocument.activeElement?.matches(
      `[data-material-focus="${retry ? 'retry-local-letter' : 'prepare-local-letter'}"]`);
    localRetryAllowed = false;
    busy = true; passiveReview = false; review = null;
    say(retry ? 'Retrying the original local preparation…' : 'Preparing the reviewed local letter…');
    render(initiatingControl ? 'check-review' : undefined,false,initiatingControl ? 'reveal' : 'preserve');
    const ownsFocus = watchDocumentRecoveryFocus(host, '[data-material-focus="check-review"]');
    let result: Awaited<ReturnType<NonNullable<MaterialService['prepareLocalLetter']>>>;
    try { result = await bounded(service.prepareLocalLetter(structuredClone(input),structuredClone(expected.intent)),options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return;
    busy = false;
    if (view !== viewIntent || writingVisit) {
      message = localUnconfirmed(input);
      render(undefined, false, 'preserve');
      return;
    }
    if (result.outcome === 'available' && agreesWithLocalChoice(result.value, input, expected, retry ? null : facts)) {
      // Another Prepare may already have committed this same operation. The
      // original must be presented explicitly before a recovered Save.
      finishLocalPreparation(result.value, retry, ownsFocus.unchanged());
    } else if (result.outcome === 'too_long' || result.outcome === 'contact_unreadable' || result.outcome === 'stale' && !retry) {
      // Nothing was committed, so there is no preparation to check or retry.
      awaitingReview = null; awaitingLocal = null;
      const returnToCheck = ownsFocus.unchanged();
      say(result.outcome === 'too_long' ? localTooLong : result.outcome === 'contact_unreadable' ? preparationUnreadableWords
        : 'The writing direction or selected evidence changed. Check the direction again. If a source changed, choose Refresh saved drafts to see the current facts.');
      render(returnToCheck ? 'check-local-letter' : undefined, false, returnToCheck ? undefined : 'preserve');
    } else {
      say(localUnconfirmed(input));
      render(ownsFocus.unchanged() ? 'check-review' : undefined,false,ownsFocus.unchanged() ? 'reveal' : 'preserve');
    }
  }

  async function checkLocalPreparation() {
    const input = awaitingReview, expected = awaitingLocal;
    if (!input || !expected || !service.recoverLocalLetter || busy || checking || loading) return;
    withdrawLocalRetry();
    const ticket = ++epoch, view = viewIntent;
    busy = true; review = null;
    say('Checking the original local letter ' + input.operationId + '…');
    render(undefined, false, 'preserve');
    const ownsFocus = watchDocumentRecoveryFocus(host, '[data-material-focus="check-review"]');
    let result: unknown;
    try { result = await bounded(service.recoverLocalLetter(structuredClone(input), structuredClone(expected.intent)), options.deadlineMs ?? 10_000); }
    catch { result = null; }
    if (disposed || ticket !== epoch) return;
    busy = false;
    if (view !== viewIntent || writingVisit) {
      message = localUnconfirmed(input);
      render(undefined, false, 'preserve');
      return;
    }
    if (localLetterRecovery(result)) {
      if (result.status === 'found' && agreesWithLocalChoice(result.review, input, expected, null)) {
        finishLocalPreparation(result.review, true, ownsFocus.unchanged());
        return;
      }
      if (result.status === 'absent' && sameLocalChoice(input) &&
          ![...reviews, ...knownLetterFiles.values(), ...recordedLetterReviews.values()].some(item => item.operation.operationId === input.operationId) &&
          !heldLocalLetters.has(input.operationId!)) {
        localRetryAllowed = true;
        say('No local letter was recorded at the time of this check. You may retry this exact preparation. Review ' + input.operationId + '.');
      }
    }
    if (!localRetryAllowed) say(localUnconfirmed(input));
    const reveal = ownsFocus.unchanged();
    render(reveal ? 'check-review' : undefined, false, reveal ? 'reveal' : 'preserve');
  }

  async function create() {
    if (!ready()) return;
    invalidateLocalChoice();
    const input = { ...request(), operationId: (options.makeId ?? newGoalId)() }, ticket = ++epoch;
    busy = true; passiveReview = false; review = null;
    say('Preparing the local draft…'); render(undefined, false, 'preserve');
    const ownsRecoveryFocus = watchDocumentRecoveryFocus(host, '[data-material-focus="review"]');
    let result: Awaited<ReturnType<MaterialService['review']>>;
    try { result = await bounded(service.review(structuredClone(input)), options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return;
    if (result.outcome === 'available' && result.value.localLetter === undefined && validCurrentReview(result.value, facts, input)) {
      const membership = await readReviewMembership(result.value);
      if (disposed || ticket !== epoch) return;
      busy = false;
      showReview(result.value, membership);
    } else if (result.outcome === 'contact_unreadable' || result.outcome === 'too_long') {
      // Nothing was prepared, so there is no review to check.
      busy = false;
      say(contactRefusalWords(result.outcome));
      const reveal = ownsRecoveryFocus.unchanged();
      render(reveal ? 'review' : undefined, false, reveal ? 'reveal' : 'preserve');
    } else {
      busy = false;
      awaitingReview = input;
      say(`The draft is not confirmed. Check review ${input.operationId} to look for its receipt.`);
      const reveal = ownsRecoveryFocus.unchanged();
      render(reveal ? 'check-review' : undefined, false, reveal ? 'reveal' : 'preserve');
    }
  }
  async function checkReview() {
    if (awaitingLocal) { await checkLocalPreparation(); return; }
    const input = awaitingReview;
    if (!input?.operationId || checking || busy) return;
    const ticket = ++epoch;
    checking = true;
    render(undefined, false, 'preserve');
    const ownsRecoveryFocus = watchDocumentRecoveryFocus(host, '[data-material-focus="check-review"]');
    let result: Awaited<ReturnType<MaterialService['list']>>;
    try { result = await bounded(service.list(context.selection.goalId, null, input.operationId), options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return;
    checking = false;
    const page = result.outcome === 'available' ? result.value : null;
    const item = page?.nextBefore === null && Array.isArray(page.reviews) && page.reviews.length === 1 ? page.reviews[0] : null;
    if (item && item.localLetter === undefined && validCurrentReview(item, null, input) && item.operation.operationId === input.operationId) {
      review = structuredClone(rememberLetter(item));
      confirmedOriginal = null;
      reviewMembership = 'nonmember';
      passiveReview = true;
      awaitingReview = null;
      say('Recovered the recorded review. Its text and sources are shown below.');
      render(ownsRecoveryFocus.stillFocused() ? 'review-heading' : undefined, false,
        ownsRecoveryFocus.unchanged() ? undefined : 'preserve');
    } else {
      say(result.outcome === 'unavailable' && result.later ? laterVersionWords : 'This exact review has not been confirmed. You can check it again.');
      const reveal = ownsRecoveryFocus.unchanged();
      render(reveal ? 'check-review' : undefined, false, reveal ? 'reveal' : 'preserve');
    }
  }
  // An exact historical read needs no new Save presentation. Only an
  // independently checked plain original can retain its existing edit route.
  async function openSavedCv(item: MaterialReview, owner: SavedCvReceipts) {
    const id = item.operation.operationId;
    const ticket = ++epoch;
    busy = true;
    render();
    const trigger = host?.ownerDocument.activeElement, position = captureDocumentScroll(host?.ownerDocument);
    let result: Awaited<ReturnType<MaterialService['list']>>;
    try { result = await bounded(service.list(context.selection.goalId, null, id), options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return;
    const found = result.outcome === 'available' && result.value.nextBefore === null && result.value.reviews.length === 1
      ? result.value.reviews[0] : null;
    const valid = found && found.operation.operationId === id && found.draft.request.kind === 'cv' &&
      found.state === 'saved' && validListedReview(found) && (fileHeld(id) || sameMaterialReview(found, item));
    owner.checkOriginal(id, valid ? found : null);
    const membership = valid && !preparationNotice && !found.draft.sectionMembership && !found.draft.authoredWording
      ? await readReviewMembership(found) : { status: 'member' as const };
    if (disposed || ticket !== epoch) return;
    const release = deferSavedPage();
    if (release) {
      await release;
      if (disposed || ticket !== epoch) return;
    }
    busy = false;
    const preserve = !!release || !position.unchanged() || trigger !== host?.ownerDocument.activeElement;
    if (valid && (owner.observe(found) ||
        owner.recorded(found) && same(found.document, item.document) && sameMaterialReview(found, item))) {
      showReview(found, membership, preserve ? 'preserve' :
        trigger instanceof HTMLElement && trigger.dataset.materialFocus === 'inspect-file' ? 'inspect-file' : 'review-heading', true);
      return;
    }
    owner.hold(id);
    heldFiles.add(id);
    fileRefusal = { id, message: result.outcome === 'unavailable' && result.later ? laterVersionWords
      : `${heldFile(id)}. Refresh saved drafts to check the original receipt.` };
    say(fileRefusal.message);
    render(undefined, false, preserve ? 'preserve' : undefined);
  }

  async function open(item: MaterialReview) {
    if (busy || pending) return;
    if (receipts && (receipts.last(item.operation.operationId) ||
        item.draft.request.kind === 'cv' && item.state === 'saved')) {
      if (!loading) await openSavedCv(item, receipts);
      return;
    }
    if (options.readLetter && item.draft.request.kind === 'letter') {
      await openStandaloneLetterReview(item, options.readLetter);
      return;
    }
    const ticket = ++epoch;
    busy = true;
    render();
    const membership = await readReviewMembership(item);
    if (disposed || ticket !== epoch) return;
    if (membership.status !== 'nonmember') {
      busy = false;
      showReview(item, membership);
      return;
    }
    let result: Awaited<ReturnType<MaterialService['present']>>;
    try { result = await bounded(service.present(structuredClone(item.operation)), options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return;
    busy = false;
    if (result.outcome === 'available' && validCurrentReview(result.value, facts) && sameMaterialReview(result.value, item) &&
        (!result.value.document || !item.document || same(result.value.document, item.document))) {
      showReview(result.value, membership);
    } else {
      say(result.outcome === 'unavailable' && result.later ? laterVersionWords : 'The saved review is unavailable or its sources changed.');
      render();
    }
  }

  async function presentLocalLetter(item: MaterialReview) {
    const root = host;
    if (!root || disposed || busy || checking || loading || pending || awaitingReview || !passiveReview ||
        review !== item || !item.localLetter || item.state !== 'reviewed') return;
    const ticket = ++epoch, view = viewIntent;
    busy = true; presentingLocal = true;
    say('Checking the original local letter for saving…');
    render(undefined, false, 'preserve');
    const ownsFocus = watchDocumentRecoveryFocus(host, '[data-material-focus="present-local-letter"]');
    let result: Awaited<ReturnType<MaterialService['present']>>;
    try { result = await bounded(service.present(structuredClone(item.operation)), options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return;
    if (result.outcome === 'available' && validCurrentReview(result.value, null) && sameMaterialReview(result.value, item) &&
        agreesWithLetterFile(result.value, firstLetterFile(item))) {
      await deferSavedPage();
      if (disposed || ticket !== epoch) return;
      busy = false; presentingLocal = false;
      if (host !== root || view !== viewIntent || writingVisit || review !== item) return;
      showReview(result.value, { status: 'nonmember' }, ownsFocus.unchanged() ? 'review-heading' : 'preserve');
      return;
    }
    busy = false; presentingLocal = false;
    if (host !== root || view !== viewIntent || writingVisit || review !== item) return;
    const focus = ownsFocus.unchanged();
    localReadRefusals.add(operationKey(item.operation));
    clearLocalPreview();
    say(`${localReadFailure} Review ${item.operation.operationId}. Refresh saved drafts to check the original review again.`);
    render(focus ? 'refresh' : undefined, false, focus ? undefined : 'preserve');
  }

  async function openStandaloneLetterReview(item: MaterialReview, read: LetterRead) {
    const root = host;
    if (!root || loading || checking) return;
    const selector = `[data-material-focus="open-${item.operation.operationId}"]`;
    const control = root.querySelector<HTMLButtonElement>(selector);
    if (!control) return;
    const ticket = ++epoch, view = viewIntent;
    const origin = watchDocumentRecoveryFocus(root, selector);
    const laterTextInteraction = textInteraction?.checkpoint();
    control.setAttribute('aria-disabled', 'true');
    const result = await readStandaloneLetter(read, item.operation);
    control.removeAttribute('aria-disabled');
    if (disposed || host !== root || !root.isConnected || draftEditor || letterEditor ||
        ticket !== epoch) return;

    const expected = knownLetter(item);
    const found = result?.letter?.original;
    const confirmed = found?.draft?.request?.kind === 'letter' && validCurrentReview(found, null, undefined, true) &&
      sameMaterialReview(found, expected) && agreesWithLetterFile(found, firstLetterFile(expected))
      ? found : null;
    if ((expected.localLetter || item.localLetter) && (!confirmed ||
        (result?.letter?.status !== 'editable' && result?.letter?.status !== 'held'))) {
      withholdLocalLetter(root, expected, view === viewIntent && origin.unchanged());
      // The letter stays withheld. Its line says why, where trying again cannot help.
      const feedback = result && 'later' in result
        ? root.querySelector(`[data-material-focus="open-${expected.operation.operationId}"] ~ [data-letter-open-feedback]`) : null;
      if (feedback) feedback.textContent = laterVersionWords;
      return;
    }
    if (view !== viewIntent) return;
    if (confirmed) {
      if (confirmed.localLetter) localReadRefusals.delete(operationKey(confirmed.operation));
      rememberLetter(confirmed);
    }
    const fileUnconfirmed = !confirmed && !!firstLetterFile(expected);
    const original = confirmed ?? (fileUnconfirmed ? unconfirmedLetterFile(expected) : expected);
    const fileHold = letterFileHold(original, expected.document, earlierRecordedFile(expected));
    const ready = !!confirmed && !fileHold && result?.letter?.status === 'editable' && result.current;
    const held = fileHold ? `Editing is held. ${fileHold}`
      : result && 'later' in result ? laterVersionWords
      : fileUnconfirmed ? 'Editing is held. The original saved file could not be confirmed.'
        : 'Editing is held. The original opportunity or its source could not be confirmed.';
    const doc = root.ownerDocument;
    const activeDocument = !writingVisit && !doc.hidden && doc.hasFocus();
    if (laterTextInteraction?.()) {
      if (!control.isConnected) return;
      const row = control.parentElement!;
      const feedback = row.querySelector<HTMLElement>('[data-letter-open-feedback]') ?? doc.createElement('span');
      if (activeDocument) feedback.setAttribute('role', 'status');
      else feedback.removeAttribute('role');
      if (!feedback.isConnected) {
        feedback.dataset.letterOpenFeedback = '';
        feedback.id = `cover-letter-open-status-${item.operation.operationId}`;
        control.setAttribute('aria-describedby', feedback.id);
        control.after(feedback);
        if (options.onLetterHistory) feedback.after(materialButton(root.ownerDocument, 'Document review history',
          `open-letter-history-${item.operation.operationId}`, () => showLetterHistory(original)));
      }
      const file = original.document
        ? ` ${fileUnconfirmed ? 'Last confirmed file' : 'Confirmed file'}: ${materialFileIdentity(original.document)}.` : '';
      feedback.textContent = ready ? `The cover letter is ready.${file} Choose Open to continue.`
        : `${held}${file} Choose Open to read the retained cover letter.`;
      if (original.document && review && sameOperation(review.operation, original.operation)) {
        root.querySelector('[data-material-focus="save"]')?.setAttribute('aria-disabled', 'true');
      }
      return;
    }
    const preserve = !activeDocument || !origin.unchanged();
    review = structuredClone(original);
    reviewMembership = 'nonmember';
    passiveReview = true;
    confirmedOriginal = ready && original.letterFileCustody?.status === 'verified' ? review : null;
    letterFeedback = ready ? null : { operation: expected.operation, history: true, fileUnconfirmed,
      message: fileHold ? 'Editing is held. Check the original in Document review history.' : held };
    message = 'The recorded cover letter is readable.';
    if (activeDocument) options.announce?.(message);
    render(preserve ? undefined : 'review-heading', false, preserve ? 'preserve' : undefined);
  }

  async function save(operation: MaterialOperation) {
    if (!review || !exactOperation(review.operation, operation) || draftOwnsReview(review) ||
        passiveReview || reviewMembership !== 'nonmember' || review.state !== 'reviewed' || loading || busy || pending) return;
    const item = structuredClone(review), ticket = ++epoch;
    pending = item; busy = true; say('Saving the document…'); render();
    const timer = setTimeout(() => {
      if (pending === item && ticket === epoch && busy) {
        busy = false; epoch++; say('The save is not confirmed. Check this same save.'); render('check');
      }
    }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<MaterialService['save']>>;
    try { result = await service.save(item.operation); }
    catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer);
    if (disposed || pending !== item || (item.localLetter && ticket !== epoch)) return;
    if (result.outcome === 'draft_owned' && !item.localLetter) {
      epoch++;
      pending = null;
      busy = false;
      checking = false;
      review = item;
      reviewMembership = 'member';
      passiveReview = true;
      say('This review belongs to a campaign CV draft. Open the saved CV draft to save its current file.');
      render('review-heading');
      void probeDraft();
      return;
    }
    if (ticket !== epoch) return;
    busy = false;
    if (result.outcome === 'available' && result.value && sameOperation(result.value.operation, item.operation) &&
        validDocument(result.value.document, item)) {
      pending = null;
      review = { ...item, state: 'saved', document: structuredClone(result.value.document) };
      confirmedOriginal = exactOperation(result.value.operation, item.operation) ? review : null;
      rememberSavedCv(review);
      say('Document saved on this device. Nothing was sent.');
      render('review-heading');
    } else {
      say(result.outcome === 'unavailable' && result.later ? laterVersionWords : 'The save is not confirmed. Check this same save.');
      render('check');
    }
  }

  async function checkRetainedLetterSave(item: MaterialReview) {
    const root = host, read = options.readLetter;
    if (!root || !read || disposed || !passiveReview || !review || review.state !== 'save_pending' ||
        !sameOperation(review.operation, item.operation) ||
        retainedSaveCheck?.reading && sameOperation(retainedSaveCheck.operation, item.operation)) return;
    const selector = '[data-material-focus="check-retained-letter-save"]';
    const control = root.querySelector<HTMLButtonElement>(selector);
    const status = root.querySelector('#retained-letter-save-status');
    const announcement = root.querySelector('#retained-letter-save-announcement');
    if (!control || !status || !announcement) return;
    retainedSaveDisplay?.abort();
    const view = viewIntent;
    const doc = root.ownerDocument;
    const focus = watchDocumentRecoveryFocus(root, selector);
    const laterTextInteraction = textInteraction?.checkpoint();
    const check = { operation: item.operation, reading: true, message: 'Checking the retained save…' };
    retainedSaveCheck = check;
    control.setAttribute('aria-disabled', 'true');
    status.textContent = check.message;
    announcement.textContent = check.message;
    const result = await bounded(read(structuredClone(context), structuredClone(item.operation)),
      options.deadlineMs ?? 10_000).catch(() => null);
    check.reading = false;
    check.message = 'This save remains unconfirmed. You can check it again.';
    if (disposed || host !== root || !root.isConnected || retainedSaveCheck !== check) return;
    control.removeAttribute('aria-disabled');
    if (letterEditor || draftEditor || !passiveReview || !review || !sameOperation(review.operation, item.operation)) return;
    const currentControl = root.querySelector(selector);
    const currentStatus = root.querySelector('#retained-letter-save-status');
    const currentAnnouncement = root.querySelector('#retained-letter-save-announcement');
    if (!currentControl || !currentStatus || !currentAnnouncement) return;
    const retained = knownLetter(item);
    const candidate = result?.original;
    const exact = candidate && validCurrentReview(candidate, null, undefined, true) &&
      sameMaterialReview(candidate, retained) && agreesWithLetterFile(candidate, firstLetterFile(retained)) ? candidate : null;
    if ((retained.localLetter || item.localLetter) && (!exact || (result?.status !== 'editable' && result?.status !== 'held'))) {
      withholdLocalLetter(root, retained, view === viewIntent && focus.unchanged());
      return;
    }
    const projected = view === viewIntent ? exact : null;
    const custody = projected?.letterFileCustody?.status;
    const settled = custody === 'verified' || custody === 'unavailable' || custody === 'unconfirmed' ? projected : null;
    if (settled) {
      rememberLetter(settled);
      review = structuredClone(settled);
      if (custody === 'verified' && result?.status === 'editable') confirmedOriginal = review;
      if (settled.document) check.message = `The saved file is confirmed. ${materialFileIdentity(settled.document)}`;
      else check.message = letterFileHold(settled, retained.document, earlierRecordedFile(settled)) ?? check.message;
      currentControl.setAttribute('aria-disabled', 'true');
    } else {
      if (custody === 'pending') check.message = 'The original save is still pending. You can check it again.';
      currentControl.removeAttribute('aria-disabled');
    }

    if (writingVisit) { writingVisit.redraw = true; return; }

    const readingText = () => {
      const selected = doc.getSelection();
      return laterTextInteraction?.() || (!!selected && !selected.isCollapsed &&
        selected.rangeCount > 0 && selected.getRangeAt(0).intersectsNode(currentStatus));
    };
    const preserveText = readingText();

    const settle = () => {
      if (readingText()) return;
      retainedSaveDisplay?.abort();
      if (!currentStatus.isConnected || retainedSaveCheck !== check) return;
      if (settled && view === viewIntent) {
        const keepPosition = !focus.unchanged();
        const resultFocus = doc.hasFocus() && doc.activeElement === currentControl ? 'review-heading' : undefined;
        render(resultFocus, false, keepPosition ? 'preserve' : undefined);
        if (!preserveText && !resultFocus) options.announce?.(check.message);
      } else {
        currentStatus.textContent = check.message;
      }
    };

    if (preserveText || !settled) currentAnnouncement.textContent = check.message;
    if (!preserveText) {
      settle();
      return;
    }
    retainedSaveDisplay = new AbortController();
    const listeners = { signal: retainedSaveDisplay.signal };
    doc.addEventListener('selectionchange', settle, listeners);
    doc.addEventListener('pointerup', settle, listeners);
    doc.addEventListener('pointercancel', settle, listeners);
    doc.defaultView?.addEventListener('blur', settle, listeners);
  }

  async function check() {
    if (!pending || busy || checking) return;
    const item = pending, ticket = ++epoch;
    checking = true; render();
    let result: Awaited<ReturnType<MaterialService['check']>>;
    try { result = await bounded(service.check(item.operation), options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch || pending !== item) return;
    checking = false;
    if (result.outcome === 'saved' && sameOperation(result.operation, item.operation) && validDocument(result.document, item)) {
      pending = null;
      review = { ...item, state: 'saved', document: structuredClone(result.document) };
      confirmedOriginal = exactOperation(result.operation, item.operation) ? review : null;
      rememberSavedCv(review);
      say('Document saved on this device. Nothing was sent.'); render('review-heading');
    } else {
      say(result.outcome === 'unavailable' && result.later ? laterVersionWords : 'The save is not confirmed. Check again before starting another.'); render('check');
    }
  }
  return {
    mount(target: HTMLElement) {
      if (disposed) return;
      if (host) retireLocalPreparation();
      retireInputCheck();
      writingVisitGeneration++;
      invalidateLocalChoice();
      if (writingVisit) closeWritingVisit(writingVisit, false);
      lookupKey?.abort(); retireSourceRead(); textInteraction?.dispose();
      if (host && host !== target && preparationHeader?.section.parentElement === host) host.replaceChildren();
      retirePreparationHeader();
      confirmedOriginal = null;
      host = target; textInteraction = observeReviewText(target); render('heading', true, undefined, true);
      if (!pending && !awaitingLocal && !busy && !checking) void load();
      void probeDraft(false, true);
    },
    unmount() {
      retireLocalPreparation();
      retireInputCheck();
      writingVisitGeneration++;
      invalidateLocalChoice();
      if (writingVisit) closeWritingVisit(writingVisit, false);
      retirePreparationHeader();
      lookupKey?.abort(); retireSourceRead(); sourceFeedback = undefined; returnedFile = undefined;
      letterTicket++; letterBusy = false; letterEditor?.dispose(); letterEditor = null;
      draftTicket++; draftBusy = false; retainedPageSelection?.controller.abort(); retainedSaveDisplay?.abort();
      textInteraction?.dispose(); textInteraction = undefined;
      draftEditor?.dispose(); draftEditor = null; contactNotices.dispose(); host?.replaceChildren(); host = null;
    },
    dispose() {
      retireInputCheck();
      writingVisitGeneration++;
      invalidateLocalChoice();
      if (writingVisit) closeWritingVisit(writingVisit, false);
      retirePreparationHeader();
      lookupKey?.abort(); retireSourceRead(); disposed = true; epoch++; letterTicket++; letterEditor?.dispose(); letterEditor = null;
      draftTicket++; retainedPageSelection?.controller.abort(); retainedSaveDisplay?.abort(); textInteraction?.dispose(); textInteraction = undefined;
      draftEditor?.dispose(); draftEditor = null; contactNotices.dispose(); host?.replaceChildren(); host = null;
    },
  };
}
