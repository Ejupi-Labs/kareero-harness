import type { DraftView, Result } from './campaign-cv-draft';
import { watchCvDecisionKeys } from './campaign-cv-decision-key';
import { matchesGraphicalPreview, type GraphicalFileService, type GraphicalReview } from './campaign-cv-graphical-file';
import { matches, type CvLayoutPreview } from './campaign-cv-layout';
import type { PhotoDecision } from './native-cv-photo';
import type { SavedDocument } from './career-documents';
import { distinctGeneratedVersion } from './campaign-material-document';
import { equalColumnsWords, isLaterVersion, laterVersionWords } from './document-lines';

export type GraphicalFileReference = { goalId: string; requestId: string; reviewDigest: string | null };
type Options = {
  source: DraftView;
  preview: CvLayoutPreview;
  photo?: PhotoDecision;
  service: GraphicalFileService;
  originalFile?: SavedDocument | null;
  originalCurrent(): boolean;
  onFilePending(pending: boolean): void;
  makeId(): string;
  active(): boolean;
  onHistory?(file: GraphicalFileReference): void;
};
type Action = 'review' | 'save' | 'check-review' | 'check-file';
const labels: Record<Action, string> = {
  review: 'Review graphical CV', save: 'Save this document',
  'check-review': 'Check review', 'check-file': 'Check saved file',
};
const widthLabels = { equal: 'Equal', wider_left: 'Wider left', wider_right: 'Wider right' } as const;

export function graphicalFileDescription(preview: Pick<CvLayoutPreview, 'layout' | 'paragraphs'>, photo: PhotoDecision = 'off') {
  const { widths, startNext } = preview.layout;
  let placement = 'Automatic flow';
  if (startNext) {
    const sections = new Set<string>();
    for (const row of preview.paragraphs) {
      const item = row.provenance;
      if (item.kind !== 'fact') continue;
      sections.add(item.id);
      if (item.id === startNext.id && item.revision === startNext.revision) {
        placement = 'Section ' + sections.size + ' starts in the next column';
        break;
      }
    }
  }
  const framing = photo === 'off' || photo.choice === null ? 'Photo off' :
    photo.choice.mode === 'fit' ? 'Fit whole photo' : 'Crop photo';
  return widthLabels[widths] + ' · ' + placement + ' · ' + framing;
}

// The review is a separate local record. No preview, Check or return can
// present a document for Save. Keep the same request after a lost reply.
export function mountGraphicalFileDecision(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  const { source, service } = options;
  const preview = structuredClone(options.preview), photo = structuredClone(options.photo ?? 'off');
  const originalFile = options.originalFile && structuredClone(options.originalFile);
  const goal = preview.binding.scope.context.selection.goalId;
  // Without a way there from this screen, say whose History holds the file.
  const historyPlace = options.onHistory ? 'Document review history' : 'this goal’s Document review history';
  let requestId: string | undefined, digest: string | null = null;
  let presented: GraphicalReview | undefined;
  let confirmedCopy: SavedDocument | undefined;
  let claimObserved = false;
  let action: Action | null = null, busy = false, blocked = false, disposed = false;
  let control: HTMLButtonElement | undefined;
  const owns = () => !disposed && host.isConnected && options.active();
  const summary = doc.createElement('p');
  summary.className = 'cv-graphical-choice';
  summary.textContent = graphicalFileDescription(preview, photo);
  const explanation = doc.createElement('p');
  explanation.className = 'hint';
  explanation.textContent = 'Review keeps this version in local history. Save creates a separate Word file. Your Plain CV and application stay unchanged.';
  const actions = doc.createElement('div');
  actions.className = 'cv-graphical-actions';
  const keys = watchCvDecisionKeys(host, () => owns() ? actions : null, () => true);
  const notice = doc.createElement('p');
  notice.className = 'cv-graphical-status';
  notice.setAttribute('role', 'status');
  notice.setAttribute('aria-atomic', 'true');
  const receipt = doc.createElement('div');
  receipt.className = 'cv-graphical-receipt';
  const history = doc.createElement('button');
  history.type = 'button';
  history.className = 'button button-secondary';
  history.textContent = 'Document review history';
  history.hidden = true;
  history.addEventListener('click', event => {
    if (!event.defaultPrevented && owns() && !history.hidden && requestId) {
      options.onHistory?.({ goalId: goal, requestId, reviewDigest: digest });
    }
  });
  actions.append(history);
  host.append(summary, explanation);
  if (originalFile) {
    const original = doc.createElement('p');
    original.textContent = 'Existing Plain file: ' + originalFile.filename + ' · Version ' + originalFile.fileVersionId;
    host.append(original);
  }
  host.append(actions, notice, receipt);

  function available(next: Action | null) {
    if (control && next !== action) {
      const prior = control;
      prior.setAttribute('aria-disabled', 'true');
      prior.tabIndex = -1;
      // Do not move a held key, focus or selected passage onto the new action.
      if (doc.activeElement === prior) prior.addEventListener('blur', () => prior.remove(), { once: true });
      else prior.remove();
      control = undefined;
    }
    action = next;
    if (requestId && (next === null || next === 'check-review' || next === 'check-file') && !receipt.hasChildNodes()) {
      const reference = doc.createElement('p');
      reference.textContent = 'Review ID ' + requestId;
      receipt.append(reference);
    }
    if (next && !control) {
      const button = doc.createElement('button');
      button.type = 'button';
      button.className = 'button button-primary';
      button.textContent = labels[next];
      button.addEventListener('click', event => {
        if (!event.defaultPrevented && owns() && !busy && !blocked && action === next &&
            control === button && button.parentElement === actions) void decide(next);
      });
      control = button;
      history.before(button);
    }
    refreshAvailability();
    history.hidden = !options.onHistory || !requestId || next === 'review';
  }

  function refreshAvailability() {
    if (busy || blocked) control?.setAttribute('aria-disabled', 'true');
    else control?.removeAttribute('aria-disabled');
  }

  function publish(value: GraphicalReview, from: Action) {
    digest = value.operation.reviewDigest;
    if (value.state === 'saved') {
      available(null);
      const file = value.document;
      const name = doc.createElement('p');
      name.className = 'cv-graphical-filename';
      name.textContent = file.filename + ' · ' + file.byteLength.toLocaleString() + ' bytes';
      const version = doc.createElement('p');
      version.textContent = 'Saved file version ' + file.fileVersionId;
      receipt.replaceChildren(name, version);
      notice.textContent = `Two-column CV saved locally. Find this version in ${historyPlace}.`;
    } else if (claimObserved) {
      available('check-file');
      notice.textContent = `Save not yet confirmed. Check this file or return to ${historyPlace}.`;
    } else if (value.state === 'file_not_kept') {
      // Without its file this review can never be saved: the next one is new.
      requestId = undefined;
      digest = null;
      receipt.replaceChildren();
      available('review');
      notice.textContent = 'Kareero no longer keeps the Word file of that review, so nothing was saved from it. Review this CV again.';
    } else if (from === 'review') {
      presented = structuredClone(value);
      available('save');
      notice.textContent = 'Revision ' + source.head.ordinal + ' reviewed. Save this document to create its own local file.';
    } else {
      available('review');
      notice.textContent = 'The review is in History. No file is confirmed. Review it again before saving.';
    }
  }

  function recheckOriginal(saveRequested: boolean) {
    presented = undefined;
    service.retire();
    available(saveRequested ? 'check-file' : null);
    notice.textContent = saveRequested
      ? `Check the original Word file in ${historyPlace}. Check this separate save before continuing.`
      : `Check the original Word file in ${historyPlace}. Return to the CV for a fresh comparison.`;
  }

  async function decide(which: Action) {
    const authorizing = which === 'review' || which === 'save';
    if (authorizing && !options.originalCurrent()) {
      recheckOriginal(false);
      return;
    }
    busy = true;
    options.onFilePending(true);
    control?.setAttribute('aria-disabled', 'true');
    const writing = which === 'save' || which === 'check-file';
    const original = presented;
    presented = undefined;
    notice.textContent = which === 'review' ? 'Reviewing the exact two-column CV…' :
      which === 'save' ? 'Saving the reviewed file locally…' : 'Checking the original operation…';
    try {
      let result: Result<GraphicalReview | null>;
      if (which === 'review') {
        requestId ??= options.makeId();
        result = options.photo === undefined
          ? await service.review(structuredClone(source), structuredClone(preview), requestId)
          : await service.review(structuredClone(source), structuredClone(preview), requestId, structuredClone(photo));
      } else if (which === 'save' && original?.state === 'reviewed') {
        result = await service.save(original);
      } else if (requestId && (which === 'check-file' || which === 'check-review')) {
        result = await service.check(goal, requestId, digest);
      } else {
        throw Error('Missing document review');
      }
      if (!owns()) return;
      const current = options.originalCurrent();
      if (result.ok && result.value && matchesGraphicalPreview(result.value, preview, photo) &&
        result.value.operation.operationId === requestId && (digest === null || digest === result.value.operation.reviewDigest) &&
        (!confirmedCopy || matches(result.value.document, confirmedCopy)) &&
        (result.value.state !== 'saved' || !originalFile ||
          distinctGeneratedVersion(result.value.document, [{ document: originalFile }]))) {
        // This decision owns one request and digest. An older review cannot
        // retract a verified claim, even if the original receipt was held.
        claimObserved ||= result.value.state === 'save_pending';
        if (!current) {
          // A change to the original can postpone the announcement, but a
          // passive Check cannot substitute another file with identical bytes.
          if (result.value.state === 'saved') confirmedCopy ??= structuredClone(result.value.document);
          digest = result.value.operation.reviewDigest;
          if (!authorizing && result.value.state === 'saved') {
            publish(result.value, which);
            notice.textContent += ` Check the original Word file separately in ${historyPlace}.`;
          } else {
            recheckOriginal(writing || claimObserved);
          }
          return;
        }
        publish(result.value, which);
        return;
      }
      if (!current) {
        recheckOriginal(writing);
        return;
      }
      if (which === 'check-review' && result.ok && result.value === null && digest === null) {
        available('review');
        notice.textContent = 'No review was found. Review the same saved CV again to continue.';
        return;
      }
      if (which === 'review' && !result.ok && ['stale_parent', 'stale_revision', 'stale_evidence'].includes(result.reason)) {
        available(null);
        notice.textContent = 'The saved CV or its sources changed. Return to the CV and refresh before reviewing.';
        return;
      }
      if (which === 'review' && !result.ok && result.reason === 'equal_columns_only') {
        available(null);
        notice.textContent = equalColumnsWords;
        return;
      }
      unresolved(writing);
      // The same controls stay: a newer version finds this request.
      if (!result.ok && isLaterVersion(result.reason)) notice.textContent = laterVersionWords;
    } catch {
      // Keep native details and local paths outside the workspace.
      if (owns()) unresolved(writing);
    } finally {
      busy = false;
      refreshAvailability();
      // Keep Check tied to this preview until the separate save is settled.
      if (owns()) options.onFilePending(action === 'check-file');
    }
  }

  function unresolved(writing: boolean) {
    if (!options.originalCurrent()) {
      recheckOriginal(writing);
      return;
    }
    if (!requestId) {
      available('review');
      notice.textContent = 'Could not start this review. Try again.';
      return;
    }
    available(writing ? 'check-file' : 'check-review');
    notice.textContent = writing
      ? `Save not confirmed. Check this file or find its review in ${historyPlace}.`
      : `Review not confirmed. Check the original request in ${historyPlace} before continuing.`;
  }

  available('review');
  return {
    setBlocked(value: boolean) { blocked = value; refreshAvailability(); },
    dispose() {
      if (disposed) return;
      disposed = true;
      keys();
      service.retire();
      presented = undefined;
    },
  };
}
