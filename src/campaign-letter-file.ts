import type { LocalLetterProjection } from './campaign-local-letter';
import { sameValue } from './campaign-cv-draft';
import { validLetterId, validLetterRevision, type LetterRevision } from './campaign-letter-draft';
import type { MaterialReview, MaterialOperation, MaterialRequest } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import type { Invoke } from './local-goals';

type Contents = { title: string; revision: LetterRevision; facts: MaterialRequest['facts']; narrative: MaterialRequest['narrative']; localLetter?: LocalLetterProjection };
export type ReviewedLetterFile = {
  input: { anchor: object; revisionId: string }; contents: Contents;
  filename: string; byteLength: number; contentDigest: string; reviewDigest: string;
};
type Currentness = { status: 'current'; file: ReviewedLetterFile; canSave: boolean } | { status: 'held'; file: ReviewedLetterFile } | { status: 'earlier'; file: ReviewedLetterFile; current: LetterRevision };
export type FileSave = { status: 'saved'; file: ReviewedLetterFile; requestId: string; origin: MaterialOperation; document: SavedDocument }
  | { status: 'pending'; file: ReviewedLetterFile; requestId: string; canFinish: boolean }
  | { status: 'unavailable'; file: ReviewedLetterFile; requestId: string; recorded: SavedDocument | null }
  | { status: 'held' | 'not_observed' | 'uncertain'; file: ReviewedLetterFile; requestId: string }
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
  let generation: Promise<unknown> | undefined;
  async function invoke(command: string, args: Record<string, unknown>) {
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      return await Promise.race([call(command, args), new Promise<null>(resolve => { timer = setTimeout(() => resolve(null), 10_000); })]);
    } catch { return null; } finally { clearTimeout(timer); }
  }
  async function fileOperation(command: 'save_campaign_letter_file' | 'continue_campaign_letter_file_save' | 'check_campaign_letter_file_save' | 'finish_campaign_letter_file_save',
    file: ReviewedLetterFile, requestId: string): Promise<FileSave | null> {
    if (!validLetterId(requestId)) return null;
    const input = { review: file.input, reviewDigest: file.reviewDigest, requestId };
    const firstClaim = command === 'save_campaign_letter_file' || command === 'continue_campaign_letter_file_save';
    const grant = firstClaim && presentation?.digest === file.reviewDigest ? presentation.token : undefined;
    if (firstClaim) presentation = undefined;
    const answer = await invoke(command, grant ? { input, presentation: grant } : { input });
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
    async review(revision: LetterRevision): Promise<Currentness | null> {
      const input = { anchor, revisionId: revision.id };
      if (disposed) return null;
      presentation = undefined;
      const reviewId = crypto.randomUUID();
      activeReview = reviewId;
      generation ??= invoke('read_campaign_letter_file_view', {});
      const view = await generation;
      if (disposed || activeReview !== reviewId) return null;
      const answer = await invoke('review_campaign_letter_file', { input, viewGeneration: validLetterId(view) ? view : null, reviewId });
      if (disposed || activeReview !== reviewId) void invoke('retire_campaign_letter_file_review', { reviewId });
      if (disposed) return null;
      if (!object(answer) || !object(answer.file)) return null;
      const file = answer.file;
      if (!sameValue(file.input, input) || !sameValue(file.contents, { title: original.draft.source.listingTitle, revision,
          facts: original.draft.request.facts, narrative: original.draft.request.narrative,
          ...(original.localLetter ? { localLetter: original.localLetter } : {}) }) ||
          file.filename !== 'Cover letter.docx' || typeof file.byteLength !== 'number' || !Number.isSafeInteger(file.byteLength) ||
          file.byteLength < 1 || file.byteLength > 512 * 1024 || !digest(file.contentDigest) || !digest(file.reviewDigest)) return null;
      const reviewed = file as unknown as ReviewedLetterFile;
      if (answer.status === 'current' && typeof answer.canSave === 'boolean') {
        if (activeReview === reviewId && answer.canSave && validLetterId(view) && validLetterId(answer.presentation)) {
          presentation = { token: answer.presentation, digest: reviewed.reviewDigest };
        }
        return { status: 'current', file: reviewed, canSave: activeReview === reviewId && !!presentation };
      }
      if (answer.status === 'held') return { status: 'held', file: reviewed };
      if (answer.status === 'earlier' && validLetterRevision(answer.current, original.operation) && answer.current.ordinal > revision.ordinal)
        return { status: 'earlier', file: reviewed, current: answer.current };
      return null;
    },
    retire() {
      presentation = undefined;
      if (activeReview) void invoke('retire_campaign_letter_file_review', { reviewId: activeReview });
      activeReview = undefined;
    },
    dispose() { disposed = true; this.retire(); },
    save: (file: ReviewedLetterFile, requestId: string) => fileOperation('save_campaign_letter_file', file, requestId),
    continue: (file: ReviewedLetterFile, requestId: string) => fileOperation('continue_campaign_letter_file_save', file, requestId),
    check: (file: ReviewedLetterFile, requestId: string) => fileOperation('check_campaign_letter_file_save', file, requestId),
    finish: (file: ReviewedLetterFile, requestId: string) => fileOperation('finish_campaign_letter_file_save', file, requestId),
  };
}
export type LetterFileService = ReturnType<typeof createLetterFileService>;
