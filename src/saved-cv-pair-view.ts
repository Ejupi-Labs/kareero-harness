import type { SavedGraphicalReview } from './campaign-cv-graphical-file';
import type { graphicalHistoryDetail } from './goal-graphical-history';
import type { SavedCvPair } from './saved-cv-pair';
import { contactCaption, laterVersionWords } from './document-lines';
import { revealWorkspaceControl } from './workspace-focus';

const problems = {
  missing: 'There is no saved Plain file for this revision. Return to the editor to review the available CV.',
  held: 'The saved pair could not be verified. Check the original saved file before trying again.',
  words: 'The saved wording could not be matched. Check the original files before trying again.',
  graphical: 'Could not verify the saved Graphical file. Check it before trying again.',
  plain: 'Could not verify the saved Plain file. Check it before trying again.',
  later: laterVersionWords,
};

export function attachSavedCvPair(
  view: ReturnType<typeof graphicalHistoryDetail>,
  file: SavedGraphicalReview,
  read: (file: SavedGraphicalReview, signal: AbortSignal) => Promise<SavedCvPair>,
  begin: () => { current(): boolean; canReveal(): boolean } | undefined,
  receipt: () => 'ready' | 'held' | 'gone',
) {
  const { panel, notice, reviewed, actions } = view;
  const doc = panel.ownerDocument;
  function text<K extends keyof HTMLElementTagNameMap>(tag: K, words = '') {
    const node = doc.createElement(tag);
    node.textContent = words;
    return node;
  }
  function button(label: string) {
    const node = text('button', label);
    node.type = 'button';
    node.className = 'button button-secondary';
    node.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    });
    return node;
  }
  const trigger = button('Compare saved CV files');
  trigger.setAttribute('aria-expanded', 'false');
  actions.prepend(trigger);
  const unavailable = text('p', 'These saved versions could not be verified together. Reopen History to check the original records.');
  unavailable.hidden = true;
  notice.before(unavailable);
  let request: AbortController | undefined;
  let back: HTMLButtonElement | undefined;
  let reader: HTMLElement | undefined;
  let image: HTMLImageElement | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let ownNotice: string | undefined;
  let waiting = false;

  let delayedNotice: AbortController | undefined;
  function selectingNotice() {
    const selection = doc.getSelection();
    return !!selection && !selection.isCollapsed && selection.rangeCount > 0 &&
      selection.getRangeAt(0).intersectsNode(notice);
  }

  function report(message: string) {
    delayedNotice?.abort();
    delayedNotice = undefined;
    if (selectingNotice()) {
      // Retire the read immediately. A selection belongs to the reader until
      // release, even when it covers the progress text itself.
      const owner = new AbortController();
      const prior = notice.firstChild;
      delayedNotice = owner;
      doc.addEventListener('selectionchange', () => {
        if (selectingNotice()) return;
        owner.abort();
        if (delayedNotice !== owner) return;
        delayedNotice = undefined;
        if (panel.isConnected && panel.contains(notice) && notice.firstChild === prior && receipt() !== 'gone') report(message);
      }, { signal: owner.signal });
      return;
    }
    ownNotice = message;
    notice.textContent = message;
  }

  function stopWaiting() {
    clearTimeout(timer);
    timer = undefined;
    if (waiting) trigger.removeAttribute('aria-disabled');
    waiting = false;
  }

  function clear() {
    back?.remove();
    back = undefined;
    delayedNotice?.abort();
    delayedNotice = undefined;
    request?.abort();
    request = undefined;
    stopWaiting();
    if (image) {
      image.onload = image.onerror = null;
      image.removeAttribute('src');
      image.remove();
      image = undefined;
    }
    if (reader) {
      reader.remove();
      reader = undefined;
      reviewed.hidden = false;
    }
    trigger.setAttribute('aria-expanded', 'false');
    if (ownNotice !== undefined && notice.textContent === ownNotice && !selectingNotice()) notice.textContent = '';
    ownNotice = undefined;
  }

  function availability(held: boolean, loading: boolean) {
    if (held || loading) {
      const ownedFocus = reader?.contains(doc.activeElement);
      if (reader || request) fail('History changed. The comparison closed.');
      trigger.setAttribute('aria-disabled', 'true');
      if (!loading && ownedFocus && view.check.isConnected) {
        view.check.focus({ preventScroll: true });
        revealWorkspaceControl(view.check);
      }
    } else if (!waiting) trigger.removeAttribute('aria-disabled');
    unavailable.hidden = !held;
  }

  function close() {
    if (!reader || !panel.contains(reader)) return;
    clear();
    trigger.focus({ preventScroll: true });
    revealWorkspaceControl(trigger);
  }

  function fail(message: string) {
    clear();
    const state = receipt();
    if (state === 'gone') return;
    if (state === 'held') trigger.setAttribute('aria-disabled', 'true');
    report(message);
    const control = button('Back to saved receipt');
    back = control;
    control.classList.add('saved-cv-pair-back');
    notice.after(control);
    control.onclick = event => {
      if (event.defaultPrevented || back !== control || !control.isConnected || control.parentElement !== panel ||
          actions.parentElement !== panel || doc.hidden || control.closest('[hidden], [inert]')) return;
      const current = receipt();
      if (current === 'gone') return;
      const usable = (node: HTMLButtonElement) => node.parentElement === actions && !node.disabled &&
        !node.closest('[hidden], [inert], [aria-disabled="true"]');
      const target = current === 'ready' && usable(trigger) ? trigger : view.check;
      if (!usable(target)) return;
      if (current === 'held') {
        // A return to Check does not resolve the hold. Keep the refusal,
        // including one waiting for the reader to release selected text.
        control.remove();
        back = undefined;
        unavailable.hidden = false;
      } else {
        const selected = selectingNotice() && (delayedNotice || ownNotice === notice.textContent);
        clear();
        if (selected) report('');
      }
      target.focus({ preventScroll: true });
      if (doc.activeElement === target) revealWorkspaceControl(target);
    };
  }

  function show(pair: Extract<SavedCvPair, { state: 'matched' }>, focus: boolean) {
    stopWaiting();
    request = undefined;
    const section = text('section');
    section.dataset.savedCvPair = '';
    section.className = 'saved-cv-pair';
    const title = text('h3', 'Compare saved CV files');
    title.tabIndex = -1;
    const dismiss = button('Close comparison');
    dismiss.onclick = close;
    const header = text('div');
    header.className = 'saved-cv-pair-heading';
    header.append(title, dismiss);
    const status = text('p', pair.equivalent
      ? 'Saved wording matches by canonical Unicode equivalence. Each file keeps its original spelling.'
      : 'The saved wording matches in both files.');
    const identities = text('ul');
    identities.className = 'saved-cv-pair-files';
    // Keep the list available to WebKit readers when its markers are hidden.
    identities.setAttribute('role', 'list');
    for (const [label, document] of [['Plain', pair.plain.document], ['Graphical', file.document]] as const) {
      identities.append(text('li', label + ' · ' + document.filename + ' · File version ' + document.fileVersionId));
    }
    const switcher = text('div');
    switcher.className = 'saved-cv-pair-switch';
    switcher.setAttribute('role', 'group');
    switcher.setAttribute('aria-label', 'Saved CV layout');
    const plain = button('Plain'), graphical = button('Graphical');
    switcher.append(plain, graphical);
    const heading = text('h4');
    const photoStatus = text('p');
    const photoFrame = text('figure');
    if (image) photoFrame.append(image, text('figcaption', 'Preview derived from the saved Graphical file'));
    const words = text('ol');
    words.className = 'saved-cv-pair-text';
    let selected: 'Plain' | 'Graphical' | undefined;
    function select(layout: 'Plain' | 'Graphical') {
      if (layout === selected || (selected && reader !== section)) return;
      const selection = doc.getSelection();
      if (selected && selection && !selection.isCollapsed && selection.rangeCount &&
          selection.getRangeAt(0).intersectsNode(words)) return;
      selected = layout;
      const isPlain = layout === 'Plain';
      plain.setAttribute('aria-pressed', String(isPlain));
      graphical.setAttribute('aria-pressed', String(!isPlain));
      heading.textContent = layout + ' · ' + (isPlain ? 'single column' : 'two columns');
      photoStatus.textContent = !isPlain && image
        ? image.alt
        : 'No photo in this file.';
      photoFrame.hidden = isPlain || !image;
      if (image) image.hidden = isPlain;
      const paragraphs = isPlain ? pair.plain.paragraphs : pair.graphical.paragraphs;
      words.setAttribute('aria-label', 'Text in the saved ' + layout + ' file');
      words.replaceChildren(...paragraphs.map(paragraph => {
        const item = text('li');
        const wording = text('p', paragraph);
        wording.style.overflowWrap = 'anywhere';
        wording.dir = 'auto';
        item.append(wording);
        return item;
      }));
      if (reader === section) report(layout + ' layout selected. ' + photoStatus.textContent);
    }
    plain.onclick = () => select('Plain');
    graphical.onclick = () => select('Graphical');
    select('Plain');
    section.append(header, status, text('p', 'Only the saved wording was checked. Page layout and recruiting software compatibility are unverified. This does not approve the CV for use.'), identities,
      text('p', 'Shared source revision ' + file.composition.revision.operationId +
        ' · ' + pair.plain.paragraphs.length + ' paragraphs'),
      switcher, heading, photoStatus, photoFrame, ...file.contactDetails ? [contactCaption(doc)] : [], words);
    section.addEventListener('keydown', event => {
      if (event.key === 'Escape' && !event.defaultPrevented && !event.isComposing) {
        event.preventDefault();
        close();
      }
    });
    reader = section;
    trigger.setAttribute('aria-expanded', 'true');
    reviewed.hidden = true;
    reviewed.before(section);
    report('Saved CV comparison ready. Plain layout selected.');
    if (focus) {
      title.focus({ preventScroll: true });
      revealWorkspaceControl(title, status);
    }
  }

  async function open() {
    if (trigger.getAttribute('aria-disabled') === 'true') return;
    if (reader) { close(); return; }
    if (doc.getSelection()?.isCollapsed === false) return;
    const visit = begin();
    if (!visit) return;
    const owner = doc.activeElement;
    const controller = new AbortController();
    request = controller;
    waiting = true;
    trigger.setAttribute('aria-disabled', 'true');
    report('Reading the saved Plain and Graphical CV files…');

    function live() {
      if (request !== controller) return false;
      if (!visit!.current()) {
        clear();
        return false;
      }
      if (doc.activeElement === owner && visit!.canReveal() && doc.getSelection()?.isCollapsed !== false) return true;
      fail('Choose Compare saved CV files again when ready.');
      return false;
    }

    timer = setTimeout(() => {
      if (live()) fail('The saved comparison took too long. Try again.');
    }, 15_000);
    try {
      const pair = await read(file, controller.signal);
      if (!live()) return;
      if (pair.state !== 'matched') {
        fail(problems[pair.state]);
        return;
      }
      const choice = file.photo === 'off' ? null : file.photo.choice;
      if (!choice && !pair.graphical.previewPng) {
        show(pair, owner === trigger);
        return;
      }
      if (!choice || !pair.graphical.previewPng) {
        fail('Could not verify the saved Graphical photo. Check the saved file before trying again.');
        return;
      }
      const photo = text('img');
      photo.hidden = true;
      photo.alt = choice.mode === 'crop' ? 'Cropped photo from the saved CV' : 'Whole photo from the saved CV';
      photo.onload = () => {
        if (!live()) return;
        photo.onload = photo.onerror = null;
        show(pair, owner === trigger);
      };
      photo.onerror = () => {
        if (live()) fail('Could not decode the saved Graphical photo. Try the comparison again.');
      };
      image = photo;
      panel.append(photo);
      photo.src = 'data:image/png;base64,' + pair.graphical.previewPng;
    } catch {
      if (live()) fail('Could not read the saved CV files. Try the comparison again.');
    }
  }

  trigger.addEventListener('click', () => { void open(); });
  function reportReceiptHold(message: string) {
    if (receipt() === 'held') report(message);
  }
  return { trigger, clear, availability, reportReceiptHold };
}
