import type { SavedDocument } from './career-documents';
import { isGoalId } from './local-goals';
import type { MaterialReview } from './campaign-reviewed-material';

export function validDocument(value: SavedDocument, review: MaterialReview): boolean {
  const filename = review.draft.request.kind === 'letter' ? 'Cover letter.docx' : 'CV variant.docx';
  return !!value && isGoalId(value.fileVersionId) && value.filename === filename &&
    value.format === 'docx' && value.interpretation === 'document' && value.contentDigest === review.contentDigest &&
    Number.isSafeInteger(value.byteLength) && value.byteLength > 0 && value.byteLength <= 512 * 1024 &&
    value.parentVersionId === null &&
    (value.duplicateOf == null || (isGoalId(value.duplicateOf) && value.duplicateOf !== value.fileVersionId));
}

export function validGeneratedFileState(review: MaterialReview): boolean {
  if (review.letterFileCustody !== undefined) return false;
  if (review.state === 'saved') return !!review.document && validDocument(review.document, review);
  return (review.state === 'reviewed' || review.state === 'save_pending') && review.document === null;
}

// Each generated origin owns a distinct version. A duplicate link requires
// equal bytes, including when two versions refer to the same unseen file.
export function distinctGeneratedVersion(document: SavedDocument, originals: Iterable<{ document: SavedDocument }>) {
  const links = new Map<string, string>();
  for (const { document: prior } of originals) {
    if (prior.fileVersionId === document.fileVersionId) return false;
    if (prior.duplicateOf) links.set(prior.fileVersionId, prior.duplicateOf);
    const linked = prior.duplicateOf === document.fileVersionId || document.duplicateOf === prior.fileVersionId ||
      (document.duplicateOf && document.duplicateOf === prior.duplicateOf);
    if (linked && (prior.byteLength !== document.byteLength || prior.contentDigest !== document.contentDigest)) return false;
  }
  // An import can only name a file that already existed. Revision order
  // need not be import order, but a cycle cannot represent earlier files.
  const seen = new Set([document.fileVersionId]);
  for (let peer = document.duplicateOf; peer; peer = links.get(peer)) {
    if (seen.has(peer)) return false;
    seen.add(peer);
  }
  return true;
}
