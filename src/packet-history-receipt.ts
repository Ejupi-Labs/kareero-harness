import { captureDocumentScroll } from './document-recovery-feedback';
import type { PacketHistoryReceipt } from './native-saved-campaign-packet-cv';
import { revealSavedCvControl, savedCvReceiptControl } from './saved-cv-receipt-view';
import { focusWithoutMovingReadingPosition } from './workspace-focus';

type Receipt = Extract<PacketHistoryReceipt, { state: 'ready' }>;

type Visit = {
  reader: HTMLElement;
  surface: HTMLElement;
  suspended(): boolean;
  check: HTMLButtonElement;
  receipt: Receipt;
  position: ReturnType<typeof captureDocumentScroll>;
  current(): boolean;
  onSuspend?(): void;
  onClose(): void;
};

/** History owns a fresh file check. The packet supplies only the return destination. */
export function presentPacketHistoryReceipt({ reader, surface, suspended, check, receipt, current, onSuspend, onClose, position }: Visit) {
  const doc = reader.ownerDocument;
  const view = doc.createElement('section'), heading = doc.createElement('h1');
  const context = doc.createElement('p'), identity = doc.createElement('p');
  const { filename, fileVersionId } = receipt.selection.document;
  view.className = 'profile packet-history-receipt';
  view.dataset.packetCvReceipt = '';
  heading.tabIndex = -1;
  heading.textContent = 'Saved CV receipt';
  context.textContent = 'Document review history';
  identity.id = 'packet-history-version-' + fileVersionId;
  identity.dir = 'auto';
  identity.textContent = `${filename} · Version ${fileVersionId}`;
  heading.setAttribute('aria-describedby', identity.id);
  const back = doc.createElement('button');
  back.type = 'button';
  back.textContent = 'Back to saved CV';
  back.dataset.packetCvAction = 'close-receipt';
  back.className = 'button button-secondary';
  let closed = false, suspendedHere = false;
  const roles = new Map<HTMLInputElement, { name: string; selected: boolean }>();
  function active() {
    return !closed && suspended() && surface.nextElementSibling === view &&
      view.isConnected && !view.closest('[hidden], [inert], [aria-hidden=true]');
  }
  const control = savedCvReceiptControl(doc, receipt.selection, active);
  view.append(context, heading, identity, back, control.panel);

  function close(restore = false) {
    if (closed) return;
    const mayReturn = restore && active() && !doc.hidden && doc.hasFocus();
    closed = true;
    control.close();
    view.remove();
    if (suspendedHere) {
      for (const [radio, saved] of roles) {
        if (!surface.contains(radio)) continue;
        radio.checked = saved.selected;
        radio.name = saved.name;
      }
      roles.clear();
      surface.hidden = false;
      surface.removeAttribute('inert');
    }
    onClose();
    if (!mayReturn || !current() || !reader.contains(check)) return;
    focusWithoutMovingReadingPosition(check);
    if (!current() || doc.activeElement !== check) return;
    position.restore();
    revealSavedCvControl(check);
  }
  back.onclick = event => {
    if (event.detail <= 1 && active() && view.contains(back)) close(true);
  };
  return {
    show() {
      if (!current() || !surface.contains(reader) || surface.closest('[hidden], [inert], [aria-hidden=true]')) {
        close();
        return;
      }
      surface.after(view);
      suspendedHere = true;
      surface.hidden = true;
      surface.setAttribute('inert', '');
      // A retained radio can clear its sibling before a cancelled click reaches
      // the packet handler. Suspend native grouping with the hidden controls.
      for (const radio of surface.querySelectorAll<HTMLInputElement>('.packet-file-roles input[type=radio][name]')) {
        roles.set(radio, { name: radio.name, selected: radio.checked });
        radio.removeAttribute('name');
      }
      if (!active()) { close(); return; }
      onSuspend?.();
      focusWithoutMovingReadingPosition(heading);
      if (active() && doc.activeElement === heading) revealSavedCvControl(heading);
    },
    close,
  };
}
