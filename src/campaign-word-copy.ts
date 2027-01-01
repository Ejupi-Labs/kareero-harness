import { revealSavedCvControl } from './saved-cv-receipt-view';
import { focusWithoutMovingReadingPosition } from './workspace-focus';
import { campaignWordCopyEnabled, type CampaignWordCopyService, type ConfirmedPacketCv, type WordCopyAction, type WordCopyResult } from './native-saved-campaign-packet-cv';

type WordCopyOptions = {
  slot: HTMLElement;
  opener: HTMLButtonElement;
  original: ConfirmedPacketCv;
  service: CampaignWordCopyService;
  current: () => boolean;
  onClose: () => void;
};

type FolderRequest = { trigger: HTMLButtonElement; interrupted: boolean };
type FolderPress = {
  key: string;
  trigger: HTMLButtonElement;
  clicked: boolean;
  interrupted: boolean;
  release?: KeyboardEvent;
};

function physicalActivation(event: KeyboardEvent) {
  if (event.key === 'Enter') return event.code === 'NumpadEnter' || event.location === 3 ? 'NumpadEnter' : 'Enter';
  if (event.key === ' ' || event.code === 'Space') return 'Space';
}

const resultDeadlineMs = 10_000;

const sharedFolder = 'That folder is shared, or Kareero could not confirm that only you can change it or a folder above it. ' +
  'No files were changed. Choose another folder, or remove other people’s permission to change it and choose it again.';

const messages: Record<Exclude<WordCopyResult['state'], 'unconfirmed'>, string> = {
  unavailable: 'The original Word files or the chosen folder could not be verified.',
  saved: 'Word copy saved in the chosen folder.',
  exists: 'A copy already exists at that location. Check the saved copy or choose another folder.',
  matches: 'The expected files match. This does not tell you when or how the copy was created.',
  missing: 'The expected saved copy is missing in the chosen folder.',
  different: 'The saved copy contains different files or contents.',
};

export function mountCampaignWordCopy({ slot, opener, original, service, current, onClose }: WordCopyOptions) {
  const doc = slot.ownerDocument, lifetime = new AbortController();
  const panel = doc.createElement('section'), heading = doc.createElement('h4'), status = doc.createElement('p');
  const controls = doc.createElement('div'), label = doc.createElement('label'), include = doc.createElement('input');
  const directory = doc.createElement('p'), files = doc.createElement('ul'), cvFile = doc.createElement('li'), letterFile = doc.createElement('li');
  const { reference, review } = original, packetVersion = reference.packet.operation.packetVersionId;
  const inputOptions = { signal: lifetime.signal, capture: true };
  const retained = () => !lifetime.signal.aborted && panel.isConnected && opener.isConnected && current() &&
    campaignWordCopyEnabled();
  const active = () => retained() && !doc.hidden && !panel.closest('[hidden], [inert], [aria-hidden="true"]');
  const selectedLetter = () => include.checked ? letterIndex : null;
  let letterIndex: number | null = null, ready = false, reviewing = false;
  let request: FolderRequest | undefined;
  let feedback: { letter: number | null; message: string; uncertain: boolean } | undefined;
  let press: FolderPress | undefined;
  let releaseTimer: ReturnType<typeof setTimeout> | undefined;

  function paragraph(text: string) {
    const node = doc.createElement('p');
    node.textContent = text; node.dir = 'auto';
    return node;
  }
  function button(text: string, key: string, activate: (node: HTMLButtonElement, event: MouseEvent) => void) {
    const node = doc.createElement('button');
    node.type = 'button'; node.className = 'button button-secondary';
    node.dataset.packetCvAction = key; node.textContent = text;
    const available = () => active() && node.getAttribute('aria-disabled') !== 'true';
    let pressedWhileUnavailable = false;
    node.addEventListener('pointerdown', event => {
      if (event.button === 0) pressedWhileUnavailable = !available();
    });
    node.addEventListener('pointercancel', () => { pressedWhileUnavailable = false; });
    node.onclick = event => {
      if (event.detail > 0 && pressedWhileUnavailable) return;
      if (!available() || event.detail > 1) return;
      activate(node, event);
    };
    return node;
  }
  const save = button('Choose folder and save', 'word-copy-save', activateFolder);
  const check = button('Check saved copy', 'word-copy-check', activateFolder);
  const back = button('Back to saved CV', 'word-copy-back', () => close(true));
  const retry = button('Check original files again', 'word-copy-originals', () => {
    if (!retry.isConnected || !doc.hasFocus() || doc.getSelection()?.isCollapsed === false) return;
    void reviewFiles();
  });
  retry.onkeydown = event => {
    if (event.repeat && physicalActivation(event)) event.preventDefault();
  };

  function close(restore: boolean) {
    const ownsFocus = restore && active() && doc.hasFocus() && doc.activeElement === back;
    lifetime.abort();
    clearTimeout(releaseTimer);
    press = undefined;
    panel.remove();
    opener.setAttribute('aria-expanded', 'false');
    onClose();
    if (ownsFocus && opener.isConnected && current()) {
      focusWithoutMovingReadingPosition(opener);
      revealSavedCvControl(opener);
    }
  }

  function updateControls() {
    for (const control of [save, check]) control.setAttribute('aria-disabled', String(!ready || !!request));
    include.disabled = !!request;
    letterFile.hidden = !include.checked;
  }

  function interrupt(event: Event) {
    const pending = request;
    if (!pending) return;
    if (event.type === 'focusin' && event.target === pending.trigger) return;
    if (event.type === 'selectionchange' && doc.getSelection()?.isCollapsed !== false) return;
    pending.interrupted = true;
  }
  for (const event of ['pointerdown', 'keydown', 'focusin', 'wheel', 'touchmove', 'selectionchange', 'visibilitychange'])
    doc.addEventListener(event, interrupt, inputOptions);

  function activateFolder(trigger: HTMLButtonElement, event: MouseEvent) {
    if (press) {
      if (event.detail === 0 && trigger === press.trigger && !press.interrupted) press.clicked = true;
      return;
    }
    // Pointer and accessibility activations need no keyboard release.
    void start(trigger, trigger === save ? 'save' : 'check');
  }

  function beginPress(event: KeyboardEvent) {
    const key = physicalActivation(event);
    if (press) {
      if (!event.repeat || key !== press.key || event.target !== press.trigger) press.interrupted = true;
      return;
    }
    const trigger = event.target === save ? save : event.target === check ? check : undefined;
    if (!key || !trigger || doc.activeElement !== trigger || !active()) return;
    press = { key, trigger, clicked: false, interrupted: event.repeat || event.defaultPrevented ||
      event.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey ||
      trigger.getAttribute('aria-disabled') === 'true' };
  }

  function endPress(event: KeyboardEvent) {
    const pending = press;
    if (!pending || pending.release || physicalActivation(event) !== pending.key) return;
    pending.release = event;
    if (event.target !== pending.trigger || event.isComposing) pending.interrupted = true;
    // Space issues its native click after keyup. Wait through that dispatch
    // and finish the physical release before opening the native modal.
    releaseTimer = setTimeout(() => {
      if (press !== pending) return;
      press = undefined;
      if (!pending.clicked || pending.interrupted || event.defaultPrevented ||
          doc.activeElement !== pending.trigger) return;
      void start(pending.trigger, pending.trigger === save ? 'save' : 'check');
    }, 0);
  }

  function interruptPress(event: Event) {
    if (!press || (event.type === 'selectionchange' && doc.getSelection()?.isCollapsed !== false)) return;
    press.interrupted = true;
  }
  doc.addEventListener('keydown', beginPress, inputOptions);
  doc.addEventListener('keyup', endPress, inputOptions);
  for (const event of ['focusout', 'pointerdown', 'wheel', 'touchmove', 'selectionchange', 'visibilitychange'])
    doc.addEventListener(event, interruptPress, inputOptions);
  doc.defaultView?.addEventListener('blur', () => {
    clearTimeout(releaseTimer);
    press = undefined;
  }, inputOptions);

  async function boundedReply<T>(operation: () => Promise<T>, unavailable: T): Promise<T> {
    if (lifetime.signal.aborted) return unavailable;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let retire!: () => void;
    const deadline = new Promise<T>(resolve => {
      retire = () => resolve(unavailable);
      timer = setTimeout(retire, resultDeadlineMs);
    });
    lifetime.signal.addEventListener('abort', retire, { once: true });
    try { return await Promise.race([operation(), deadline]); }
    finally {
      clearTimeout(timer);
      lifetime.signal.removeEventListener('abort', retire);
    }
  }

  async function start(trigger: HTMLButtonElement, action: WordCopyAction) {
    if (!active() || request || !ready || !doc.hasFocus() || doc.getSelection()?.isCollapsed === false) return;
    focusWithoutMovingReadingPosition(trigger);
    if (!active() || doc.activeElement !== trigger) return;
    const selected = selectedLetter();
    if (include.checked && selected === null) return;
    const pending: FolderRequest = { trigger, interrupted: false };
    request = pending;
    const owns = () => active() && request === pending && !pending.interrupted &&
      doc.activeElement === trigger && doc.getSelection()?.isCollapsed !== false &&
      selected === selectedLetter();
    feedback = undefined;
    status.textContent = action === 'save' ? 'Choose a folder for these Word files.' : 'Choose the parent folder to check.';
    updateControls();
    let finishing = false;
    try {
      const choice = await service.choose(original, selected, action);
      if (!owns()) {
        if (retained()) status.textContent = 'Folder choice ended. Choose again when you are ready.';
        return;
      }
      if (choice.state === 'cancelled') { status.textContent = 'Folder choice cancelled. No files were changed.'; return; }
      if (choice.state === 'shared') { status.textContent = sharedFolder; return; }
      if (choice.state !== 'chosen') { status.textContent = messages.unavailable; return; }
      finishing = true;
      status.textContent = action === 'save' ? 'Saving the selected Word files…' : 'Checking the selected Word files…';
      const result = await boundedReply<WordCopyResult>(() => service.finish(original, selected, action, choice.ticket),
        { state: 'unconfirmed' });
      if (retained() && request === pending) publishResult(result.state, selected, action);
    } catch {
      if (retained() && request === pending) {
        if (finishing) publishResult('unconfirmed', selected, action);
        else status.textContent = messages.unavailable;
      }
    } finally {
      if (request === pending) {
        request = undefined;
        if (retained()) updateControls();
      }
    }
  }

  function publishResult(state: WordCopyResult['state'], letter: number | null, action: WordCopyAction) {
    feedback = { letter, message: state === 'unconfirmed' ? uncertain(action) : messages[state], uncertain: state === 'unconfirmed' };
    showFeedback();
  }

  function showFeedback() {
    if (!feedback) return;
    if (feedback.letter === selectedLetter()) status.textContent = feedback.message;
    else if (feedback.uncertain) {
      const selection = feedback.letter === null ? 'CV only' : 'CV and cover letter';
      status.textContent = `Earlier choice (${selection}). ${feedback.message} Select those same files to check that copy.`;
    } else {
      feedback = undefined;
      status.textContent = '';
    }
  }

  function uncertain(action: WordCopyAction) {
    return action === 'save'
      ? 'Kareero could not confirm whether the files were saved. Choose Check saved copy to verify the folder.'
      : 'Kareero could not confirm the saved copy. Choose Check saved copy to try the check again.';
  }

  panel.dataset.packetWordCopy = '';
  panel.className = 'packet-word-copy';
  heading.id = 'packet-word-copy-' + packetVersion + '-' + reference.memberIndex;
  heading.textContent = 'Save a Word copy'; heading.tabIndex = -1;
  panel.setAttribute('aria-labelledby', heading.id);
  opener.setAttribute('aria-expanded', 'true');
  opener.setAttribute('aria-controls', heading.id + '-panel');
  panel.id = heading.id + '-panel';
  include.type = 'checkbox';
  include.onchange = () => {
    if (request) request.interrupted = true;
    updateControls();
    showFeedback();
  };
  label.hidden = true;
  label.dir = 'auto';
  directory.textContent = 'Subfolder: Kareero application ' + packetVersion;
  cvFile.textContent = 'CV variant.docx';
  letterFile.textContent = 'Cover letter.docx';
  files.append(cvFile, letterFile);
  status.setAttribute('role', 'status');
  status.id = heading.id + '-status';
  retry.setAttribute('aria-describedby', status.id);
  controls.className = 'packet-cv-actions'; controls.append(save, check, back);
  panel.append(heading, paragraph(review.draft.source.listingTitle),
    paragraph('Packet version ' + packetVersion),
    paragraph(review.document.filename + ' · Version ' + review.document.fileVersionId),
    label, directory, files,
    paragraph('This copies personal files outside Kareero to the chosen folder. Other people may be able to read that folder, or it may be copied to a cloud service. No application is sent. Check saved copy compares the files without changing them.'),
    status, controls);
  updateControls();
  slot.append(panel);
  if (active() && doc.activeElement === opener && doc.hasFocus()) {
    focusWithoutMovingReadingPosition(heading);
    revealSavedCvControl(heading);
  }

  function unavailableOriginals() {
    if (!retained()) return;
    if (!retry.isConnected) panel.insertBefore(retry, label);
    retry.setAttribute('aria-disabled', 'false');
    status.textContent = 'The original Word files could not be verified. No copy was made.';
  }

  async function reviewFiles() {
    if (reviewing || ready || !active()) return;
    reviewing = true;
    const recovering = retry.isConnected;
    retry.setAttribute('aria-disabled', 'true');
    status.textContent = 'Checking the original Word files…';
    try {
      // Each attempt has its own deadline. A late reply cannot resolve a later attempt.
      const result = await boundedReply(() => service.review(original), { state: 'unavailable' });
      if (!retained()) return;
      if (result.state !== 'ready') { unavailableOriginals(); return; }
      letterIndex = result.letterIndex;
      include.checked = false;
      if (letterIndex !== null) {
        const letter = reference.packet.binding.members[letterIndex];
        label.append(include, doc.createTextNode(' Include my cover letter · ' + letter.filename + ' · Version ' + letter.fileVersionId));
        label.hidden = false;
      }
      ready = true;
      updateControls();
      // Keep the disabled action in place so the following controls do not move on focus.
      if (recovering) retry.tabIndex = -1;
      status.textContent = recovering ? 'Original Word files verified. No copy was made.' : '';
    } catch {
      unavailableOriginals();
    } finally {
      reviewing = false;
    }
  }
  if (active()) void reviewFiles();
  return { close };
}
