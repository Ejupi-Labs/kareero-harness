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
  const active = () => !lifetime.signal.aborted && panel.isConnected && opener.isConnected && current() &&
    campaignWordCopyEnabled() && !doc.hidden && !panel.closest('[hidden], [inert], [aria-hidden="true"]');
  let letterIndex: number | null = null, ready = false;
  let request: { trigger: HTMLButtonElement; interrupted: boolean } | undefined;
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
    node.onclick = event => {
      if (!active() || event.detail > 1 || node.getAttribute('aria-disabled') === 'true') return;
      activate(node, event);
    };
    return node;
  }
  const save = button('Choose folder and save', 'word-copy-save', activateFolder);
  const check = button('Check saved copy', 'word-copy-check', activateFolder);
  const back = button('Back to saved CV', 'word-copy-back', () => close(true));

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

  async function start(trigger: HTMLButtonElement, action: WordCopyAction) {
    if (!active() || request || !ready || !doc.hasFocus() || doc.getSelection()?.isCollapsed === false) return;
    focusWithoutMovingReadingPosition(trigger);
    if (!active() || doc.activeElement !== trigger) return;
    const selected = include.checked ? letterIndex : null;
    if (include.checked && selected === null) return;
    const pending = { trigger, interrupted: false };
    request = pending;
    const owns = () => active() && request === pending && !pending.interrupted &&
      doc.activeElement === trigger && doc.getSelection()?.isCollapsed !== false &&
      selected === (include.checked ? letterIndex : null);
    status.textContent = action === 'save' ? 'Choose a folder for these Word files.' : 'Choose the parent folder to check.';
    updateControls();
    let finishing = false;
    try {
      const choice = await service.choose(original, selected, action);
      if (!owns()) {
        if (active()) status.textContent = 'Folder choice ended. Choose again when you are ready.';
        return;
      }
      if (choice.state === 'cancelled') { status.textContent = 'Folder choice cancelled. No files were changed.'; return; }
      if (choice.state !== 'chosen') { status.textContent = messages.unavailable; return; }
      finishing = true;
      const result = await service.finish(original, selected, action, choice.ticket);
      if (!active()) return;
      status.textContent = result.state === 'unconfirmed' ? uncertain(action) : messages[result.state];
    } catch {
      if (active()) status.textContent = finishing ? uncertain(action) : messages.unavailable;
    } finally {
      if (request === pending) request = undefined;
      if (active()) updateControls();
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
  };
  label.hidden = true;
  label.dir = 'auto';
  directory.textContent = 'Subfolder: Kareero application ' + packetVersion;
  cvFile.textContent = 'CV variant.docx';
  letterFile.textContent = 'Cover letter.docx';
  files.append(cvFile, letterFile);
  status.setAttribute('role', 'status');
  status.textContent = 'Checking the original Word files…';
  controls.className = 'packet-cv-actions'; controls.append(save, check, back);
  panel.append(heading, paragraph(review.draft.source.listingTitle),
    paragraph('Packet version ' + packetVersion),
    paragraph(review.document.filename + ' · Version ' + review.document.fileVersionId),
    label, directory, files,
    paragraph('This copies personal files outside Kareero to the chosen folder, which may be shared or synced. No application is sent. Check saved copy compares the files without changing them.'),
    status, controls);
  updateControls();
  slot.append(panel);
  if (active() && doc.activeElement === opener && doc.hasFocus()) {
    focusWithoutMovingReadingPosition(heading);
    revealSavedCvControl(heading);
  }

  async function reviewFiles() {
    try {
      const result = await service.review(original);
      if (!active()) return;
      if (result.state !== 'ready') { status.textContent = messages.unavailable; return; }
      letterIndex = result.letterIndex;
      if (letterIndex !== null) {
        const letter = reference.packet.binding.members[letterIndex];
        label.append(include, doc.createTextNode(' Include my cover letter · ' + letter.filename + ' · Version ' + letter.fileVersionId));
        label.hidden = false;
      }
      ready = true;
      status.textContent = '';
      updateControls();
    } catch {
      if (active()) status.textContent = messages.unavailable;
    }
  }
  if (active()) void reviewFiles();
  return { close };
}
