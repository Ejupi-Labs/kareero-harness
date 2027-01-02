import { isLaterVersion, type DocumentContactDetails } from './document-lines';
import { validFinishedFileParagraphs, validLocalLetterProjection, type LocalLetterProjection } from './campaign-local-letter';
import { sameValue } from './campaign-cv-draft';
import { validLetterId, validLetterRevision, type LetterRevision } from './campaign-letter-draft';
import type { MaterialReview, MaterialOperation, MaterialRequest } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import type { Invoke } from './local-goals';

type Contents = { title: string; revision: LetterRevision; facts: MaterialRequest['facts']; narrative: MaterialRequest['narrative']; localLetter?: LocalLetterProjection; contactDetails?: DocumentContactDetails };
export type ReviewedLetterFile = {
  input: { anchor: object; revisionId: string }; contents: Contents;
  filename: string; byteLength: number; contentDigest: string; reviewDigest: string;
};
type Currentness = { status: 'current'; file: ReviewedLetterFile; canSave: boolean } | { status: 'held'; file: ReviewedLetterFile } | { status: 'earlier'; file: ReviewedLetterFile; current: LetterRevision } | { status: 'later_version' };
export type FileSave = { status: 'saved'; file: ReviewedLetterFile; requestId: string; origin: MaterialOperation; document: SavedDocument }
  | { status: 'pending'; file: ReviewedLetterFile; requestId: string; canFinish: boolean }
  | { status: 'unavailable'; file: ReviewedLetterFile; requestId: string; recorded: SavedDocument | null }
  | { status: 'held' | 'not_observed' | 'uncertain' | 'later_version'; file: ReviewedLetterFile; requestId: string }
  | { status: 'earlier'; file: ReviewedLetterFile; requestId: string; current: LetterRevision };

const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const digest = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);

function matchesDocument(document: unknown, file: ReviewedLetterFile): document is SavedDocument {
  return object(document) && validLetterId(document.fileVersionId) && document.format === 'docx' &&
    document.interpretation === 'document' && document.filename === file.filename &&
    document.contentDigest === file.contentDigest && document.byteLength === file.byteLength && document.parentVersionId === null &&
    (document.duplicateOf === null || validLetterId(document.duplicateOf) && document.duplicateOf !== document.fileVersionId);
}

export function createLetterFileService(call: Invoke, anchor: object, original: MaterialReview) {
  let activeReview: string | undefined, disposed = false;
  let presentation: { token: string; digest: string } | undefined;
  let retiring = Promise.resolve();
  async function invoke(command: string, args: Record<string, unknown>) {
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      return await Promise.race([call(command, args), new Promise<null>(resolve => { timer = setTimeout(() => resolve(null), 10_000); })]);
    } catch (reason) { return isLaterVersion(reason) ? reason : null; } finally { clearTimeout(timer); }
  }
  function retireReview(reviewId: string) {
    const pending = invoke('retire_campaign_letter_file_review', { reviewId });
    // A replacement must wait until the renderer has asked native custody to
    // retire its earlier work. A lost acknowledgement still clears local use.
    retiring = Promise.all([retiring, pending]).then(() => undefined);
  }
  function retireActive() {
    presentation = undefined;
    const previous = activeReview;
    activeReview = undefined;
    if (previous) retireReview(previous);
  }
  function retireIfCurrent(reviewId: string) {
    if (activeReview === reviewId) retireActive();
  }
  async function fileOperation(command: 'save_campaign_letter_file' | 'continue_campaign_letter_file_save' | 'check_campaign_letter_file_save' | 'finish_campaign_letter_file_save',
    file: ReviewedLetterFile, requestId: string): Promise<FileSave | null> {
    if (!validLetterId(requestId)) return null;
    const input = { review: file.input, reviewDigest: file.reviewDigest, requestId };
    const firstClaim = command === 'save_campaign_letter_file' || command === 'continue_campaign_letter_file_save';
    const grant = firstClaim && presentation?.digest === file.reviewDigest ? presentation.token : undefined;
    const claimingReview = firstClaim ? activeReview : undefined;
    if (firstClaim) presentation = undefined;
    const answer = await invoke(command, grant ? { input, presentation: grant } : { input });
    if (claimingReview) retireIfCurrent(claimingReview);
    if (isLaterVersion(answer)) return { status: 'later_version', file, requestId };
    if (!object(answer) || !sameValue(answer.file, file) || answer.requestId !== requestId) return null;
    if (answer.status === 'pending') {
      return { status: 'pending', file, requestId, canFinish: command === 'check_campaign_letter_file_save' && answer.canFinish === true };
    }
    if (answer.status === 'unavailable') {
      if (!(answer.recorded === null || matchesDocument(answer.recorded, file))) return null;
      return { status: 'unavailable', recorded: answer.recorded, file, requestId };
    }
    if (answer.status === 'held' || answer.status === 'uncertain' ||
        answer.status === 'not_observed' && command === 'check_campaign_letter_file_save') {
      return { status: answer.status, file, requestId };
    }
    if (answer.status === 'earlier' && firstClaim &&
        validLetterRevision(answer.current, original.operation) && answer.current.ordinal > file.contents.revision.ordinal) {
      return { status: 'earlier', file, requestId, current: answer.current };
    }
    const document = answer.document, origin = { operationId: requestId, reviewDigest: file.reviewDigest };
    if (answer.status !== 'saved' || !sameValue(answer.origin, origin) || !matchesDocument(document, file)) return null;
    return { status: 'saved', file, requestId, origin, document };
  }
  return {
    hasLocalLetter: !!original.localLetter,
    async review(revision: LetterRevision): Promise<Currentness | null> {
      const input = { anchor, revisionId: revision.id };
      if (disposed) return null;
      retireActive();
      if (original.localLetter?.letter.version === 'v2' && (!validLetterRevision(revision, original.operation) ||
          !validLocalLetterProjection(original.localLetter, original) || !validFinishedFileParagraphs(original.localLetter, revision.wording))) return null;
      const reviewId = crypto.randomUUID();
      activeReview = reviewId;
      await retiring;
      if (disposed || activeReview !== reviewId) return null;
      const view = await invoke('read_campaign_letter_file_view', {});
      if (disposed || activeReview !== reviewId) return null;
      const answer = await invoke('review_campaign_letter_file', { input, viewGeneration: validLetterId(view) ? view : null, reviewId });
      const current = !disposed && activeReview === reviewId;
      if (!current) retireReview(reviewId);
      if (disposed) return null;
      if (isLaterVersion(answer)) {
        retireIfCurrent(reviewId);
        return { status: 'later_version' };
      }
      if (!object(answer) || !object(answer.file)) {
        retireIfCurrent(reviewId);
        return null;
      }
      const file = answer.file;
      if (!sameValue(file.input, input) || !sameValue(file.contents, { title: original.draft.source.listingTitle, revision,
          facts: original.draft.request.facts, narrative: original.draft.request.narrative,
          ...(original.draft.contactDetails ? { contactDetails: original.draft.contactDetails } : {}),
          ...(original.localLetter ? { localLetter: original.localLetter } : {}) }) ||
          file.filename !== 'Cover letter.docx' || typeof file.byteLength !== 'number' || !Number.isSafeInteger(file.byteLength) ||
          file.byteLength < 1 || file.byteLength > 512 * 1024 || !digest(file.contentDigest) || !digest(file.reviewDigest)) {
        retireIfCurrent(reviewId);
        return null;
      }
      const reviewed = file as unknown as ReviewedLetterFile;
      if (answer.status === 'current' && typeof answer.canSave === 'boolean') {
        if (current && answer.canSave && validLetterId(view) && validLetterId(answer.presentation)) {
          presentation = { token: answer.presentation, digest: reviewed.reviewDigest };
          return { status: 'current', file: reviewed, canSave: true };
        }
        retireIfCurrent(reviewId);
        return { status: 'current', file: reviewed, canSave: false };
      }
      retireIfCurrent(reviewId);
      if (answer.status === 'held') return { status: 'held', file: reviewed };
      if (answer.status === 'earlier' && validLetterRevision(answer.current, original.operation) && answer.current.ordinal > revision.ordinal)
        return { status: 'earlier', file: reviewed, current: answer.current };
      return null;
    },
    retire: retireActive,
    dispose() { disposed = true; retireActive(); },
    save: (file: ReviewedLetterFile, requestId: string) => fileOperation('save_campaign_letter_file', file, requestId),
    continue: (file: ReviewedLetterFile, requestId: string) => fileOperation('continue_campaign_letter_file_save', file, requestId),
    check: (file: ReviewedLetterFile, requestId: string) => fileOperation('check_campaign_letter_file_save', file, requestId),
    finish: (file: ReviewedLetterFile, requestId: string) => fileOperation('finish_campaign_letter_file_save', file, requestId),
  };
}
export type LetterFileService = ReturnType<typeof createLetterFileService>;
