import { observeReviewText } from './review-text-interaction';
import { eligiblePassage, type PassageConfirmation, type PassagePositions, type PassageReply,
  type SavedCvReceipts, type TextComparison } from './saved-cv-receipt';

type Selection = NonNullable<ReturnType<SavedCvReceipts['select']>>;
type Action = Parameters<Selection['requiredPassages']>[0];
type Paragraphs = Extract<TextComparison, { state: 'matches' }>['paragraphs'];

const roles = [
  ['name', 'Name', 'My name'],
  ['contact', 'Contact details', 'Contact details'],
  ['essential', 'Essential text', 'Essential text'],
] as const;
let nextReview = 0;

export function mountRequiredPassages(doc: Document, selection: Selection, paragraphs: Paragraphs,
  current: () => boolean, reveal: (element: HTMLElement) => void, availableHere: () => boolean,
  textSurface: HTMLElement, clearTemporaryReview: () => void, pendingChanged: (busy: boolean) => void) {
  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  }
  const id = 'required-passages-' + ++nextReview;
  const file = selection.document.filename + ' · Version ' + selection.document.fileVersionId;
  const block = element('section');
  block.dataset.savedCvRequiredPassages = '';
  block.setAttribute('aria-label', 'Required passages');
  const status = element('p'), content = element('div'), actions = element('div');
  actions.className = 'saved-cv-inspection-actions';
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  status.id = id + '-status';
  let request: AbortController | undefined, retired = false, verified = false;
  let offer: Extract<PassageReply, { state: 'prepared' }> | undefined;
  let latest: PassageConfirmation | null = null;
  let focusChanges = 0;
  const lifetime = new AbortController();
  const reading = observeReviewText(textSurface);
  doc.addEventListener('focusin', () => { focusChanges++; }, { signal: lifetime.signal });
  const active = () => !retired && block.isConnected && current();

  function focus(target: HTMLElement) {
    target.focus({ preventScroll: true });
    reveal(target);
  }

  function button(label: string, choose: (button: HTMLButtonElement) => void) {
    const control = element('button', label);
    control.type = 'button';
    control.className = 'button button-secondary';
    control.setAttribute('aria-describedby', status.id);
    let beganEnabled = true;
    const available = () => active() && block.contains(control) && !request && control.getAttribute('aria-disabled') !== 'true';
    control.addEventListener('pointerdown', event => { if (event.button === 0) beganEnabled = available(); });
    control.addEventListener('pointercancel', () => { beganEnabled = true; });
    control.addEventListener('keydown', event => {
      if ((event.key === 'Enter' || event.key === ' ') && !available()) event.preventDefault();
      if (event.key === ' ' && !event.repeat) beganEnabled = available();
    });
    control.addEventListener('keyup', event => { if (event.key === ' ' && !beganEnabled) { beganEnabled = true; event.preventDefault(); } });
    control.addEventListener('click', event => {
      const admitted = beganEnabled;
      beganEnabled = true;
      if (!event.defaultPrevented && admitted && available()) choose(control);
    });
    return control;
  }

  function hide(control: HTMLButtonElement, hidden: boolean) {
    control.tabIndex = hidden ? -1 : 0;
    control.setAttribute('aria-disabled', String(hidden || !!request));
    if (hidden) {
      if (doc.activeElement !== control) control.remove();
    } else if (control.parentElement !== actions) {
      const after = [read, prepare, check].slice([read, prepare, check].indexOf(control) + 1)
        .find(next => next.parentElement === actions);
      actions.insertBefore(control, after ?? null);
    }
  }
  const read = button('Read my confirmed passages', trigger => void perform(trigger, { action: 'read' }));
  read.setAttribute('aria-label', read.textContent + ' · ' + file);
  const prepare = button('Confirm required passages for this version', trigger => void perform(trigger, { action: 'prepare' }));
  const check = button('Check saved passages', trigger => {
    const operationId = selection.pendingPassageId();
    if (operationId) void perform(trigger, { action: 'check', operationId });
  });
  for (const control of [read, prepare, check]) control.addEventListener('blur', () => queueMicrotask(update));

  const busy = () => !!request || !!offer;
  function update() {
    if (retired) return;
    pendingChanged(busy());
    const pending = !!selection.pendingPassageId();
    const available = selection.canReadPassages() && availableHere();
    hide(read, !!offer || pending || !available);
    hide(prepare, !available || !verified || !!offer || pending || latest?.revision === 256);
    hide(check, !available || !pending);
    prepare.textContent = latest ? 'Change required passages for this version' : 'Confirm required passages for this version';
  }
  actions.append(read, prepare, check);
  block.append(actions, status, content);

  const factNumbers = new Map<string, number>();
  const originals = paragraphs.map(({ source }, index) => {
    if (source.kind === 'opportunity') return paragraphs[index].style === 'heading' ? 'Job title · Opportunity' : 'Title · Opportunity';
    if (source.kind === 'contact_details') return 'Paragraph ' + (index + 1) + ' · Your contact details';
    if (source.kind === 'narrative') return 'Paragraph ' + (index + 1) + ' · Selected narrative · Version ' + source.fileVersionId;
    const key = source.id + '/' + source.revision;
    const number = factNumbers.get(key) ?? factNumbers.size + 1;
    factNumbers.set(key, number);
    return 'Paragraph ' + (index + 1) + ' · Profile fact ' + number;
  });

  function passage(index: number) {
    const row = paragraphs[index];
    const group = element('div');
    const words = element('p', row.text);
    words.dataset.passageText = '';
    words.dir = 'auto';
    if (row.source.kind !== 'contact_details') words.lang = selection.language;
    group.append(element('p', originals[index] + (row.equivalent ? ' · Saved Unicode spelling' : '')), words);
    if (row.source.kind === 'fact' || row.source.kind === 'narrative') {
      const details = element('details');
      details.dataset.passageReference = '';
      const reference = row.source.kind === 'fact'
        ? 'Fact ' + row.source.id + ' · Revision ' + row.source.revision
        : 'Version ' + row.source.fileVersionId + ' · SHA-256 ' + row.source.contentDigest;
      details.append(element('summary', 'Source reference'), element('p', reference));
      group.append(details);
    }
    return group;
  }

  function heading(label: string) {
    const title = element('h4', label);
    title.tabIndex = -1;
    return title;
  }

  function selectedWords(positions: PassagePositions) {
    const list = element('div');
    list.className = 'saved-cv-required-words';
    for (const [role, label] of roles) {
      const group = element('section');
      const numbers = positions[role];
      group.append(element('h5', label), ...(typeof numbers === 'number' ? [numbers] : numbers).map(n => passage(n - 1)));
      list.append(group);
    }
    return list;
  }

  function showConfirmation(record: PassageConfirmation, focusResult: boolean) {
    const title = heading('Confirmed required passages');
    const utc = new Date(record.confirmedAtMs).toISOString();
    const date = element('time', utc.replace('T', ' ').replace('Z', ' UTC'));
    date.dateTime = utc;
    const attribution = element('p', 'Workspace owner · Revision ' + record.revision + ' · ');
    attribution.append(date);
    const detail = element('p', record.predecessor
      ? 'This revision replaced the earlier choice for this version. Page inspection is a separate step.'
      : 'This record belongs to this private workspace. Page inspection is a separate step.');
    const result = element('section');
    result.append(title, element('p', file), attribution, detail, selectedWords(record.positions));
    content.replaceChildren(result);
    if (focusResult) focus(title);
  }

  function showForm(prepared: Extract<PassageReply, { state: 'prepared' }>, focusResult: boolean) {
    const title = heading('Choose required passages');
    const form = element('div');
    const selectionRows = paragraphs.map((row, index) => {
      const group = passage(index);
      if (!eligiblePassage(row)) return { group, inputs: [] as HTMLInputElement[] };
      const controls = element('fieldset');
      controls.dataset.passageChoices = '';
      controls.append(element('legend', 'Choose roles for paragraph ' + (index + 1)));
      const inputs = roles.map(([role, , label]) => {
        const input = element('input');
        input.type = role === 'name' ? 'radio' : 'checkbox';
        input.name = id + '-' + role;
        input.id = input.name + '-' + index;
        const caption = element('label', label);
        caption.htmlFor = input.id;
        const choice = element('div');
        choice.append(input, caption);
        controls.append(choice);
        return input;
      });
      group.append(controls);
      return { group, inputs };
    });
    const selections = (role: number) => selectionRows.flatMap(({ inputs }, index) => inputs[role]?.checked ? [index + 1] : []);
    const positionList = () => ({ name: selections(0)[0], contact: selections(1), essential: selections(2) });
    let nearby: HTMLButtonElement | undefined;
    function openSummary(trigger: HTMLButtonElement) {
      const positions = positionList();
      if (content.firstElementChild !== form || !form.contains(trigger) ||
          (trigger !== review && trigger !== nearby) || offer !== prepared ||
          !positions.name || !positions.contact.length || !positions.essential.length) return;
      const summary = element('div'), summaryHeading = heading('Review required passages');
      const edit = button('Edit choices', () => {
        if (offer !== prepared || content.firstElementChild !== summary || !form.contains(trigger)) return;
        content.replaceChildren(form);
        focus(trigger);
      });
      const save = button('Save required passages', source => {
        if (offer !== prepared || content.firstElementChild !== summary) return;
        void perform(source, { action: 'confirm', operationId: prepared.operationId, positions });
      });
      summary.append(summaryHeading, element('p', file), element('p',
        'This record belongs to this private workspace. Page inspection is a separate step.'));
      if (prepared.previous) summary.append(element('p', 'Saving adds a revision for this version.'));
      const buttons = element('div');
      buttons.className = 'saved-cv-inspection-actions';
      buttons.append(save, edit, button('Cancel', source => void perform(source,
        { action: 'cancel', operationId: prepared.operationId })));
      summary.append(selectedWords(positions), buttons);
      content.replaceChildren(summary);
      focus(summaryHeading);
    }
    const review = button('Review required passages', openSummary);
    function updateReview(changed = -1) {
      const positions = positionList();
      const complete = !!positions.name && positions.contact.length > 0 && positions.essential.length > 0;
      review.setAttribute('aria-disabled', String(!complete));
      const group = complete && changed >= 0 && changed + 1 < selectionRows.length ? selectionRows[changed].group : undefined;
      if (nearby && nearby.parentElement === group) return;
      nearby?.remove();
      nearby = undefined;
      if (!group) return;
      nearby = button('Review choices now', openSummary);
      group.append(nearby);
    }
    form.addEventListener('change', event => {
      if (content.firstElementChild !== form || offer !== prepared) return;
      const changed = selectionRows.findIndex(({ inputs }) => inputs.some(input => input === event.target));
      if (changed >= 0) updateReview(changed);
    });
    const buttons = element('div');
    buttons.className = 'saved-cv-inspection-actions';
    buttons.append(review, button('Cancel', source => void perform(source, { action: 'cancel', operationId: prepared.operationId })));
    form.append(title, element('p', file),
      element('p', 'Choose one name passage and at least one passage for contact details and essential text. You can give a paragraph more than one role.'),
      ...selectionRows.map(row => row.group), buttons);
    updateReview();
    content.replaceChildren(form);
    if (focusResult) focus(title);
  }

  function leavePreviousResult() {
    return new Promise<void>(resolve => {
      const finish = () => {
        content.removeEventListener('focusout', moved);
        lifetime.signal.removeEventListener('abort', finish);
        resolve();
      };
      const moved = () => queueMicrotask(() => { if (!content.contains(doc.activeElement)) finish(); });
      lifetime.signal.addEventListener('abort', finish, { once: true });
      content.addEventListener('focusout', moved);
    });
  }

  async function perform(trigger: HTMLButtonElement, action: Action) {
    if (request || !active() || !availableHere() || !selection.canReadPassages()) return;
    if (action.action === 'prepare') clearTemporaryReview();
    const at = focusChanges;
    const ownsFocus = () => focusChanges === at && doc.activeElement === trigger;
    const changeInReading = reading.checkpoint();
    const controller = new AbortController();
    request = controller;
    update();
    status.textContent = action.action === 'confirm' ? 'Saving required passages…' : 'Checking required passages…';
    const result = await selection.requiredPassages(action, paragraphs, active, controller.signal)
      .catch((): PassageReply => ({ state: 'unconfirmed', reason: 'inspection_unavailable' }));
    // A recheck can finish while the person is reading the previous source.
    // Keep that node until they leave, then replace the result in one step.
    let deferred = false;
    while (active() && request === controller) {
      const held = reading.waitForRelease(undefined, undefined, false);
      if (held) {
        deferred = true;
        await held.released;
      } else if (content.contains(doc.activeElement) && !ownsFocus()) {
        deferred = true;
        status.textContent = 'The earlier result is still shown. Leave this section to see the new check.';
        await leavePreviousResult();
      } else break;
    }
    if (request !== controller) return;
    request = undefined;
    if (!active()) { update(); return; }
    const handoff = ownsFocus() && !deferred && !changeInReading();
    if (action.action === 'read') verified = result.state === 'read';
    if (result.state === 'read') {
      latest = result.confirmation;
      status.textContent = latest ? 'Required passages found for this version.' : 'No required passages have been confirmed for this version.';
      if (latest) showConfirmation(latest, handoff);
      else content.replaceChildren();
    } else if (result.state === 'prepared') {
      offer = result;
      status.textContent = '';
      showForm(result, handoff);
    } else if (result.state === 'confirmed' || result.state === 'checked') {
      offer = undefined;
      latest = result.confirmation;
      verified = result.state === 'confirmed';
      status.textContent = 'Required passages saved for this version.';
      content.querySelectorAll('button').forEach(button => button.setAttribute('aria-disabled', 'true'));
      showConfirmation(result.confirmation, handoff);
    } else if (action.action === 'cancel') {
      offer = undefined;
      status.textContent = result.state === 'cancelled' ? 'Required passage choices cancelled.' : 'The cancellation could not be checked. Read the saved passages to continue.';
      content.replaceChildren();
      if (result.state !== 'cancelled') verified = false;
      update();
      if (handoff) focus(result.state === 'cancelled' ? prepare : read);
    } else {
      if (action.action === 'confirm') {
        offer = undefined;
        verified = false;
        if (!selection.pendingPassageId()) selection.discardPassageOffer();
        content.querySelectorAll('button').forEach(button => button.setAttribute('aria-disabled', 'true'));
      }
      if (action.action === 'read' || action.action === 'prepare') {
        latest = null;
        verified = false;
        content.replaceChildren();
      }
      status.textContent = selection.pendingPassageId()
        ? 'The save could not be confirmed. Choose Check saved passages to check this exact save.'
        : 'Required passages could not be verified for this version. You can still check the saved text.';
      update();
      if (handoff && selection.pendingPassageId()) focus(check);
    }
    update();
  }

  function dispose() {
    retired = true;
    request?.abort();
    lifetime.abort();
    pendingChanged(false);
    reading.dispose();
    selection.discardPassageOffer();
  }
  update();
  return { block, dispose, update, pending: busy };
}
