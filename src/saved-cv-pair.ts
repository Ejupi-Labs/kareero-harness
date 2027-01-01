import { exactOperation } from './campaign-cv-draft';
import { sameGraphicalVersion } from './goal-graphical-history';
import { validGraphicalReview, type GraphicalReview, type GraphicalFileService, type SavedFileContents, type SavedGraphicalReview } from './campaign-cv-graphical-file';
import { denseArray, fields, matches } from './campaign-cv-layout';
import { isLaterVersion, sameContactDetails, twoColumnLines } from './document-lines';
import { distinctGeneratedVersion } from './campaign-material-document';
import { sameMaterialReview, type MaterialReview } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import type { Invoke } from './local-goals';
import { readMaterialHistoryPage } from './native-campaign-reviewed-material';
import { validSavedPhotoPreview } from './native-cv-photo';
import { SavedCvReceipts } from './saved-cv-receipt';

export type SavedCvPair =
  | { state: 'matched'; plain: { document: SavedDocument; paragraphs: string[] }; graphical: SavedFileContents; equivalent: boolean }
  | { state: 'missing' | 'held' | 'words' | 'graphical' | 'plain' | 'later' };

function sameSource(plain: MaterialReview, graphical: SavedGraphicalReview) {
  const { revision, binding: { scope: { context, publication } } } = graphical.composition;
  const { campaignId, pantaContextId, assessmentId, selection, kind } = plain.draft.request;
  return kind === 'cv' && exactOperation(plain.operation, revision) &&
    campaignId === context.campaignId && pantaContextId === context.pantaContextId &&
    assessmentId === context.assessmentId && matches(selection, context.selection) &&
    matches(plain.draft.eligibility.observationRevision, publication) &&
    matches(plain.draft.paragraphs, graphical.paragraphs) && sameContactDetails(plain.draft, graphical);
}

export function createSavedCvPairs(call: Invoke, goalId: string, receipts: SavedCvReceipts,
  readGraphical: GraphicalFileService['readContents']) {
  const known = new Map<string, MaterialReview>();
  const layouts = new Map<string, GraphicalReview>();
  const files = new Map<string, { document: SavedDocument }>();
  const versions = new Map<string, string>();
  const holds = new Set<string>();

  function hold(id: string) {
    holds.add(id);
  }

  function held(id: string) {
    if (receipts.held(id)) hold(id);
    return holds.has(id);
  }

  // Keep the first known file even when refreshing replaces the visible History page.
  // Disagreements affect only the optional comparison until History is reopened.
  function rememberFile(id: string, document: SavedDocument) {
    const owner = versions.get(document.fileVersionId);
    if (owner && owner !== id) {
      hold(owner);
      hold(id);
      return;
    }
    const previous = files.get(id);
    if (previous) {
      if (!matches(document, previous.document)) hold(id);
      return;
    }
    if (!distinctGeneratedVersion(document, files.values())) {
      hold(id);
      return;
    }
    versions.set(document.fileVersionId, id);
    files.set(id, { document: structuredClone(document) });
  }

  function observeGraphical(review: GraphicalReview) {
    const id = review.operation.operationId;
    const earlier = layouts.get(id);
    if (known.has(id) || (earlier && !sameGraphicalVersion(earlier, review))) hold(id);
    if (review.document) rememberFile(id, review.document);
    if (!held(id)) layouts.set(id, structuredClone(review));
  }

  function observe(review: MaterialReview) {
    const id = review.operation.operationId;
    if (layouts.has(id)) hold(id);
    if (held(id)) return;
    const earlier = known.get(id), recorded = receipts.last(id);
    const document = review.state === 'saved' ? review.document : null;
    if ((earlier && (!sameMaterialReview(review, earlier) ||
        (earlier.document && !matches(document, earlier.document)) ||
        (earlier.state === 'save_pending' && review.state === 'reviewed'))) ||
        (recorded && !matches(document, recorded))) {
      hold(id);
      return;
    }
    if (document) rememberFile(id, document);
    if (!held(id)) known.set(id, structuredClone(review));
  }

  async function read(file: SavedGraphicalReview, signal: AbortSignal): Promise<SavedCvPair> {
    if (signal.aborted || !validGraphicalReview(file, goalId) || file.state !== 'saved') return { state: 'held' };
    observeGraphical(file);
    const original = structuredClone(file);
    const { binding, root, revision } = original.composition;
    const id = revision.operationId;
    const current = () => !signal.aborted && matches(file, original) &&
      ![id, root.operationId, original.operation.operationId].some(held);
    if (!current()) return { state: 'held' };

    let cancel!: () => void;
    const interrupted = new Promise<undefined>(resolve => { cancel = () => resolve(undefined); });
    signal.addEventListener('abort', cancel, { once: true });
    const scopedCall: Invoke = async (command, args) => {
      if (!current()) return null;
      const value = await Promise.race([call(command, args), interrupted]);
      if (!current()) return null;
      if (command === 'list_campaign_materials' &&
          (!fields(value, ['reviews', 'nextBefore']) || !denseArray(value.reviews))) return null;
      return value;
    };
    let failure: 'graphical' | 'held' | 'plain' = 'graphical';
    try {
      const graphical = await Promise.race([readGraphical(goalId, original), interrupted]);
      if (!current()) return { state: 'held' };
      if (graphical && !graphical.ok && isLaterVersion(graphical.reason)) return { state: 'later' };
      if (!graphical?.ok || !fields(graphical.value, ['paragraphs', 'previewPng']) ||
          !matches(graphical.value.paragraphs, twoColumnLines(original).map(row => row.text)) ||
          !validSavedPhotoPreview(graphical.value.previewPng, original.photo)) return { state: 'graphical' };

      failure = 'held';
      const page = await readMaterialHistoryPage(scopedCall, goalId, null, id);
      if (!current() || page.outcome !== 'available' || page.value.items.length !== 1) return { state: 'held' };
      const item = page.value.items[0];
      if (!('review' in item)) return { state: 'held' };
      const plain = item.review;
      if (!sameSource(plain, original)) {
        hold(id);
        return { state: 'held' };
      }
      if (plain.membershipRoot) observe(plain.membershipRoot);
      observe(plain);
      if (!current()) return { state: 'held' };
      if (plain.state === 'reviewed' && plain.document === null) return { state: 'missing' };
      if (plain.state !== 'saved' || !plain.document) return { state: 'held' };
      if (!distinctGeneratedVersion(plain.document, [{ document: original.document }])) {
        hold(id);
        return { state: 'held' };
      }

      failure = 'plain';
      // The ordinary adapter verifies the saved claim and compares the bytes.
      // Give this read its own selection so cancellation cannot retire another reader's proof.
      const pairReceipts = new SavedCvReceipts(goalId, scopedCall);
      if (!pairReceipts.observe(plain)) return { state: 'plain' };
      const reader = pairReceipts.select(plain, 'history');
      if (!reader) return { state: 'plain' };
      try {
        const verified = await reader.read(current);
        if (!current()) return { state: 'held' };
        if (verified.state !== 'confirmed') return { state: 'plain' };
        const { lineage } = verified.binding;
        if (lineage.kind !== 'draft' || lineage.draftId !== binding.draftId || !exactOperation(lineage.root, root) ||
            lineage.claimId !== id || lineage.revisionId !== id || !exactOperation(lineage.exportedReview, revision)) return { state: 'plain' };
        const decoded = await reader.compare(current, signal);
        if (!current()) return { state: 'held' };
        if (decoded.state === 'unavailable') return { state: 'plain' };
        if (decoded.state !== 'matches') return { state: 'words' };
        const paragraphs = decoded.paragraphs.map(row => row.text);
        const other = graphical.value.paragraphs;
        if (paragraphs.length !== other.length ||
            !paragraphs.every((line, index) => line.normalize('NFC') === other[index].normalize('NFC'))) return { state: 'words' };
        return { state: 'matched', plain: { document: structuredClone(plain.document), paragraphs },
          graphical: structuredClone(graphical.value), equivalent: paragraphs.some((line, index) => line !== other[index]) };
      } finally {
        reader.retire();
      }
    } catch {
      return { state: current() ? failure : 'held' };
    } finally {
      signal.removeEventListener('abort', cancel);
    }
  }

  return { observe, observeGraphical, hold, held, read };
}
