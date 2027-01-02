import type { GraphicalReview } from './campaign-cv-graphical-file';
import { graphicalFileDescription } from './campaign-cv-graphical-action';
import { sameValue } from './campaign-cv-draft';
import { frozenPhotoAppearance } from './career-document-origin';
import type { HistoryItem } from './campaign-reviewed-material';
import type { DocumentHistoryItem } from './native-campaign-reviewed-material';
import { paintHistoryChoice, shortJobTitle, type referenceCues } from './history-choice';
import { contactCaption, markContactLine, twoColumnLines } from './document-lines';
import { laterVersionWords } from './unreadable-review';

export type GraphicalItem = Exclude<DocumentHistoryItem, HistoryItem>;
export const isGraphicalItem = (item: DocumentHistoryItem): item is GraphicalItem =>
  'graphical' in item || 'graphicalUnavailable' in item;

export function historyPosition(item: DocumentHistoryItem) {
  if ('graphicalUnavailable' in item) return item.graphicalUnavailable.operationId;
  if ('graphical' in item) return item.graphical.operation.operationId;
  if ('unreadable' in item) return item.unreadable.operationId;
  return ('review' in item ? item.review : item.unavailable).operation.operationId;
}

export function sameGraphicalVersion(earlier: GraphicalReview, next: GraphicalReview) {
  return sameValue(earlier.operation, next.operation) && sameValue(earlier.composition, next.composition) &&
    sameValue(earlier.photo, next.photo) && earlier.byteLength === next.byteLength && earlier.contentDigest === next.contentDigest &&
    sameValue(earlier.paragraphs, next.paragraphs) && sameValue(earlier.contactDetails, next.contactDetails) &&
    (earlier.state !== 'saved' || next.state === 'saved' && sameValue(earlier.document, next.document)) &&
    (earlier.state !== 'save_pending' || next.state === 'save_pending' || next.state === 'saved') &&
    (earlier.state !== 'file_not_kept' || next.state === 'file_not_kept');
}

function stateText(review: GraphicalReview) {
  if (review.state === 'saved') return 'Saved locally';
  if (review.state === 'save_pending') return 'Save not confirmed';
  return review.state === 'file_not_kept' ? 'Reviewed · File not kept' : 'Reviewed · File not saved';
}

export function graphicalRowKey(item: GraphicalItem) {
  const id = historyPosition(item);
  return 'graphical' in item ? id + ':graphical:' + item.graphical.operation.reviewDigest : id + ':unavailable';
}

export function paintGraphicalChoice(button: HTMLButtonElement, item: GraphicalItem, cues: ReturnType<typeof referenceCues>) {
  const review = 'graphical' in item ? item.graphical : null;
  const id = historyPosition(item), file = review?.document;
  const title = review ? `Graphical CV · ${review.paragraphs[0].text}` : 'Graphical CV review unavailable';
  let state = '', nextStep = '';
  if (review) {
    state = stateText(review);
    button.removeAttribute('aria-disabled');
  } else if ('graphicalUnavailable' in item) {
    const why = item.graphicalUnavailable.reason;
    state = why === 'collision' ? 'Conflicting reviews share this ID.' :
      why === 'unsupported' ? 'Needs a later version of Kareero.' : 'The original document could not be verified.';
    nextStep = why === 'unsupported' ? laterVersionWords :
      'Refresh to try again. If this does not change, save the two-column CV again from its saved CV.';
    button.setAttribute('aria-disabled', 'true');
  }
  const action = review ? 'Open graphical CV review' : 'Graphical CV review unavailable';
  const label = [action, shortJobTitle(review?.paragraphs[0].text ?? ''), state,
    file ? cues.label('Version', file.fileVersionId) : cues.label('Review', id)].filter(Boolean).join(' · ');
  const description = review ? graphicalFileDescription({ ...review.composition, paragraphs: review.paragraphs }, review.photo) : '';
  paintHistoryChoice(button, {
    binding: graphicalRowKey(item), label, name: [label, file?.filename, description].filter(Boolean).join(' · '),
    reference: file ? `File version ${file.fileVersionId}` : `Review ID ${id}`,
    reviewReference: file ? `Review ID ${id}` : '',
    title, filename: file?.filename ?? '', source: '', order: '',
    reason: description || nextStep,
  });
}

export function graphicalHistoryDetail(doc: Document, review: GraphicalReview) {
  function text<K extends keyof HTMLElementTagNameMap>(tag: K, words: string) {
    const node = doc.createElement(tag); node.textContent = words; return node;
  }
  const panel = doc.createElement('section');
  panel.dataset.graphicalReview = review.operation.operationId;
  panel.className = 'graphical-history-detail';
  const title = text('h2', 'Graphical CV · ' + review.paragraphs[0].text);
  title.tabIndex = -1;
  const status = text('p', stateText(review));
  const choice = text('p', graphicalFileDescription({ ...review.composition, paragraphs: review.paragraphs }, review.photo));
  const photo = frozenPhotoAppearance(review.photo);
  panel.append(title, status, choice);
  if (photo.metrics) panel.append(text('p', 'Photo print size and resolution · ' + photo.metrics));
  if (review.document) {
    const file = review.document;
    panel.append(text('p', file.filename + ' · ' + file.byteLength.toLocaleString() + ' bytes'),
      text('p', 'File version ' + file.fileVersionId));
  } else {
    const again = 'Return to the editor to review the current CV before saving a separate file.';
    panel.append(text('p', review.state === 'save_pending'
      ? 'Check the original save. This does not create another file.'
      : review.state === 'file_not_kept'
        ? 'This review was never saved, and Kareero no longer keeps its Word file. ' + again : again));
  }
  const proof = doc.createElement('details');
  proof.append(text('summary', 'Review and file details'), text('p', 'Review ID ' + review.operation.operationId),
    text('p', 'Saved source ' + review.composition.revision.operationId),
    text('p', 'DOCX · ' + review.byteLength.toLocaleString() + ' bytes · SHA-256'),
    text('code', review.contentDigest));
  const check = text('button', review.state === 'reviewed' || review.state === 'file_not_kept' ? 'Check review' : 'Check saved file');
  const edit = text('button', 'Return to editor');
  const actions = doc.createElement('div');
  actions.className = 'actions';
  for (const control of [check, edit]) {
    control.type = 'button'; control.className = 'button button-secondary';
    control.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    });
  }
  actions.append(check, edit);
  const notice = text('p', '');
  notice.setAttribute('role', 'status');
  const reviewed = doc.createElement('div');
  const order = doc.createElement('ol');
  for (const row of twoColumnLines(review)) {
    const item = text('li', row.text);
    markContactLine(item, row);
    order.append(item);
  }
  reviewed.append(text('h3', 'Reading order'), ...review.contactDetails ? [contactCaption(doc)] : [], order);
  panel.append(proof, actions, text('p', 'Return checks the latest saved CV locally. This earlier review stays in History.'),
    notice, reviewed);
  return { panel, title, status, edit, check, notice, reviewed, actions };
}
