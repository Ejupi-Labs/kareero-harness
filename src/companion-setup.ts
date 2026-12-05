export type CompanionPairing = {
  status: 'unpaired' | 'paired' | 'conflict' | 'unsupported' | 'unavailable';
  extensionId: string;
};
export type CompanionSetup = (action: 'status' | 'pair' | 'unpair') => Promise<CompanionPairing>;

const messages: Record<CompanionPairing['status'], string> = {
  unpaired: 'The Kareero native host is ready to pair with Chrome.',
  paired: 'The native host is registered for this Companion.',
  conflict: 'Chrome has an existing native host registration that Kareero cannot replace.',
  unsupported: 'Chrome pairing is unavailable on this installation.',
  unavailable: 'Kareero could not verify the installed native host.',
};

export function mountCompanionSetup(host: HTMLElement, setup: CompanionSetup, back: () => void, announce: (message: string) => void) {
  const doc = host.ownerDocument;
  let disposed = false;
  let busy = false;
  let pairing: CompanionPairing | null = null;
  let confirm: 'pair' | 'unpair' | null = null;
  let message = '';
  let needsStatus = false;

  function paragraph(text: string) {
    const p = doc.createElement('p');
    p.textContent = text;
    return p;
  }
  function button(label: string, key: string, action: () => void, disabled = busy) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.dataset.companionFocus = key;
    control.textContent = label;
    control.disabled = disabled;
    control.onclick = action;
    return control;
  }
  function draw(focus: string) {
    const section = doc.createElement('section');
    section.className = 'detail';
    const heading = doc.createElement('h1');
    heading.textContent = 'Kareero Companion for Chrome';
    heading.dataset.companionFocus = 'heading';
    heading.tabIndex = -1;
    const feedback = paragraph(message || 'Checking local pairing…');
    feedback.dataset.companionFocus = 'status';
    feedback.tabIndex = -1;
    feedback.setAttribute('role', 'status');
    section.append(heading, feedback);
    if (pairing?.status === 'paired' || pairing?.status === 'unpaired' || pairing?.status === 'conflict') {
      section.append(paragraph('Companion extension ID: ' + pairing.extensionId));
      section.append(paragraph('Install Kareero Companion from the Kareero distribution in the Chrome profile you use for applications. '
        + 'Then open Companion from Chrome to attach a reviewed application tab.'));
    }
    if (!needsStatus && !confirm && (pairing?.status === 'unpaired' || pairing?.status === 'paired')) {
      const action = pairing.status === 'paired' ? 'unpair' : 'pair';
      section.append(button(action === 'pair' ? 'Pair the local host' : 'Remove this pairing', action, () => {
        confirm = action;
        draw('confirm');
      }));
    }
    if (confirm) {
      const action = confirm;
      section.append(paragraph(action === 'pair'
        ? 'Allow this Companion extension ID to connect to the installed Kareero host.'
        : 'Remove the registration for this Companion from Chrome. The extension stays installed.'));
      section.append(button(action === 'pair' ? 'Confirm pairing' : 'Confirm removal', 'confirm', () => void change(action)),
        button('Cancel', 'cancel', () => { confirm = null; draw(action); }));
    }
    section.append(button('Check local pairing', 'refresh', () => void change('status')),
      button('Back', 'back', back, false));
    host.replaceChildren(section);
    section.querySelector<HTMLElement>('[data-companion-focus="' + focus + '"]')?.focus();
  }
  async function change(action: 'status' | 'pair' | 'unpair') {
    if (busy || disposed || (needsStatus && action !== 'status')) return;
    confirm = null;
    busy = true;
    message = action === 'status' ? 'Checking local pairing…' : 'Updating local pairing…';
    draw('status');
    try {
      const observed = await setup(action);
      if (disposed) return;
      pairing = observed;
      needsStatus = action !== 'status' && pairing.status !== (action === 'pair' ? 'paired' : 'unpaired');
      message = messages[pairing.status];
    } catch {
      if (disposed) return;
      pairing = null;
      needsStatus = true;
      message = 'Pairing could not be verified. Check the local registration before changing it again.';
    } finally {
      if (!disposed) {
        busy = false;
        announce(message);
        draw('status');
      }
    }
  }
  draw('heading');
  void change('status');
  return { dispose() { disposed = true; host.replaceChildren(); } };
}
