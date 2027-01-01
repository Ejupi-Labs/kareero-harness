import type { GraphicalFileService, SavedFileContents, SavedGraphicalReview } from './campaign-cv-graphical-file';
import type { graphicalHistoryDetail } from './goal-graphical-history';
import { contactCaption, isLaterVersion, laterVersionWords } from './document-lines';
import { revealWorkspaceControl } from './workspace-focus';

type FileVisit = {
  current(): boolean;
  canReveal(): boolean;
};

export function attachSavedFileReader(
  view: ReturnType<typeof graphicalHistoryDetail>, file: SavedGraphicalReview,
  read: GraphicalFileService['readContents'], begin: () => FileVisit | undefined,
) {
  const { panel, notice, reviewed, actions } = view;
  const doc = panel.ownerDocument;
  const trigger = doc.createElement('button');
  trigger.textContent = 'Read saved file';
  trigger.type = 'button';
  trigger.className = 'button button-primary';
  trigger.setAttribute('aria-expanded', 'false');
  actions.prepend(trigger);

  let attempt = 0;
  let reader: HTMLElement | undefined;
  let image: HTMLImageElement | undefined;
  let busy = false;

  function clear(clearNotice = true) {
    attempt++;
    if (image) {
      image.onload = image.onerror = null;
      image.removeAttribute('src');
      image.remove();
      image = undefined;
    }
    reader?.remove();
    reader = undefined;
    reviewed.hidden = false;
    busy = false;
    trigger.removeAttribute('aria-disabled');
    trigger.setAttribute('aria-expanded', 'false');
    if (clearNotice) notice.textContent = '';
  }

  function close() {
    clear();
    trigger.focus({ preventScroll: true });
    revealWorkspaceControl(trigger);
  }

  function show(contents: SavedFileContents, focus: boolean) {
    const section = doc.createElement('section');
    section.dataset.savedContents = '';
    section.className = 'saved-file-contents';
    const title = doc.createElement('h3');
    title.textContent = 'Inside the saved file';
    title.tabIndex = -1;
    const dismiss = doc.createElement('button');
    dismiss.type = 'button';
    dismiss.textContent = 'Close saved file';
    dismiss.className = 'button button-secondary';
    dismiss.addEventListener('click', close);
    const header = doc.createElement('div');
    header.className = 'saved-file-heading';
    header.append(title, dismiss);
    const status = doc.createElement('p');
    status.textContent = 'Needs inspection · Page layout has not been checked.';
    section.append(header, status);
    if (image) {
      image.hidden = false;
      const figure = doc.createElement('figure');
      const caption = doc.createElement('figcaption');
      caption.textContent = 'Photo embedded in this Word file';
      figure.append(image, caption);
      section.append(figure);
    } else {
      const empty = doc.createElement('p');
      empty.textContent = 'No photo in this file.';
      section.append(empty);
    }
    const list = doc.createElement('ol');
    list.setAttribute('aria-label', 'Text in the saved Word file');
    for (const paragraph of contents.paragraphs) {
      const item = doc.createElement('li');
      item.textContent = paragraph;
      if (file.contactDetails) {
        item.dir = 'auto';
        item.style.overflowWrap = 'anywhere';
      }
      list.append(item);
    }
    if (file.contactDetails) section.append(contactCaption(doc));
    section.append(list);
    section.addEventListener('keydown', event => {
      if (event.key === 'Escape' && !event.defaultPrevented && !event.isComposing) {
        event.preventDefault();
        close();
      }
    });
    reader = section;
    busy = false;
    trigger.setAttribute('aria-expanded', 'true');
    trigger.removeAttribute('aria-disabled');
    reviewed.hidden = true;
    reviewed.before(section);
    notice.textContent = 'Saved text matches the review.';
    if (focus) {
      title.focus({ preventScroll: true });
      revealWorkspaceControl(title, status);
    }
  }

  function fail(reason?: unknown) {
    clear();
    notice.textContent = isLaterVersion(reason) ? laterVersionWords : 'Could not read this saved file. Try again or check the saved version.';
  }

  async function open() {
    if (busy || trigger.hasAttribute('aria-disabled')) return;
    if (reader) { close(); return; }
    const visit = begin();
    if (!visit) return;
    const ticket = ++attempt;
    const owner = doc.activeElement;
    busy = true;
    trigger.setAttribute('aria-disabled', 'true');
    notice.textContent = 'Reading saved file…';

    const live = () => {
      if (ticket !== attempt || !busy || !visit.current()) return false;
      if (doc.activeElement === owner && visit.canReveal() && doc.getSelection()?.isCollapsed !== false) return true;
      clear();
      notice.textContent = 'Choose Read saved file again when ready.';
      return false;
    };

    try {
      const goalId = file.composition.binding.scope.context.selection.goalId;
      const result = await read(goalId, file);
      if (!live()) return;
      if (!result.ok) { fail(result.reason); return; }
      const contents = result.value;
      if (!contents.previewPng) { show(contents, owner === trigger); return; }
      const photo = doc.createElement('img');
      photo.hidden = true;
      photo.alt = file.photo !== 'off' && file.photo.choice?.mode === 'crop'
        ? 'Cropped photo from the saved CV' : 'Whole photo from the saved CV';
      photo.onload = () => {
        if (!live()) return;
        photo.onload = photo.onerror = null;
        show(contents, owner === trigger);
      };
      photo.onerror = () => { if (live()) fail(); };
      image = photo;
      panel.append(photo);
      photo.src = 'data:image/png;base64,' + contents.previewPng;
    } catch { if (live()) fail(); }
  }

  trigger.addEventListener('keydown', event => {
    if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
  });
  trigger.addEventListener('click', () => { void open(); });
  return {
    dismiss() { if (busy || reader) clear(); },
    hold() {
      const ownedFocus = reader?.contains(doc.activeElement);
      // History owns the shared notice while withdrawing this receipt.
      clear(false);
      trigger.setAttribute('aria-disabled', 'true');
      if (ownedFocus) {
        view.check.focus({ preventScroll: true });
        revealWorkspaceControl(view.check);
      }
    },
  };
}
