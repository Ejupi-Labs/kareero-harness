import './earlier-letter-review.css';
import type { MaterialReview } from './campaign-reviewed-material';
import { changedLetterSlots, letterSlots, sameLetterOperation, validLetterRevision, validWording,
  type LetterSlot, type LetterWording } from './campaign-letter-draft';
import type { EarlierLetterChoice, EarlierLetterReader } from './earlier-letter-wording';
import { laterVersionWords } from './document-lines';

type Editor = {
  available: () => boolean;
  check: () => Promise<boolean>;
  insert: (wording: Partial<LetterWording>) => void;
};
type Page<T> = { rows: T[]; before: string | null; started: boolean };
const emptyPage = <T>(): Page<T> => ({ rows: [], before: null, started: false });

function posting(letter: MaterialReview) {
  const { source, eligibility, request } = letter.draft;
  const { authority, tenant, postingId } = source.officialSource;
  const organization = (eligibility.observationRevision as { organization?: string | null }).organization;
  return [source.listingTitle, organization, `${authority} / ${tenant} / ${postingId}`, request.language].filter(Boolean).join(' · ');
}

export function earlierLetterReview(doc: Document, target: MaterialReview, reader: EarlierLetterReader, editor: Editor,
  signal: AbortSignal) {
  const root = doc.createElement('div');
  root.className = 'earlier-letter-review';
  const button = (label: string, action: () => void, primary = false) => {
    const control = doc.createElement('button');
    control.type = 'button'; control.className = `button button-${primary ? 'primary' : 'secondary'}`;
    control.textContent = label;
    control.onclick = () => {
      if (control.isConnected && root.contains(control) && !control.closest('[hidden]') &&
          control.getAttribute('aria-disabled') !== 'true') action();
    };
    return control;
  };
  const text = <K extends keyof HTMLElementTagNameMap>(tag: K, value: string) => {
    const node = doc.createElement(tag); node.textContent = value; return node;
  };
  const opener = button('Use wording from another letter in this goal', open);
  const panel = doc.createElement('section'); panel.id = 'earlier-letter-chooser'; panel.hidden = true;
  panel.setAttribute('aria-labelledby', 'earlier-letter-heading');
  opener.setAttribute('aria-controls', panel.id); opener.setAttribute('aria-expanded', 'false');
  const current = text('p', `Current vacancy · ${posting(target)}`);
  current.className = 'earlier-letter-destination';
  const content = doc.createElement('div'); content.className = 'earlier-letter-content';
  const status = text('p', ''); status.setAttribute('role', 'status');
  const cancel = button('Cancel', () => close(true));
  panel.append(current, content, status, cancel); root.append(opener, panel);
  let generation = 0, busy = false;
  let letters = emptyPage<MaterialReview>(), revisions = emptyPage<EarlierLetterChoice>();
  let selectedSource: MaterialReview | undefined;
  let applyFocus: Element | null = null, applying = false;
  let updateApply: (() => void) | undefined;

  function owns(ticket: number) {
    return root.isConnected && !panel.hidden && editor.available() && ticket === generation;
  }
  function update() {
    if (!editor.available() && !panel.hidden) close(false);
    root.hidden = !editor.available();
  }
  function close(restoreFocus: boolean) {
    reader.cancelPending();
    ++generation; busy = false; applying = false; updateApply = undefined;
    panel.hidden = true; content.replaceChildren(); status.textContent = '';
    opener.hidden = false; opener.setAttribute('aria-expanded', 'false');
    root.hidden = !editor.available();
    if (restoreFocus && !root.hidden && root.isConnected) opener.focus();
  }
  function interrupt() { if (!panel.hidden) close(false); }
  function cancelInsertion() {
    if (!applying) return;
    ++generation; applying = busy = false;
    status.textContent = 'Wording was not inserted. Review your selection to try again.';
    updateApply?.();
  }
  doc.addEventListener('focusin', event => {
    if (applying && event.target !== applyFocus) cancelInsertion();
  }, { signal });
  doc.addEventListener('pointerdown', event => {
    if (applying && event.target !== applyFocus) cancelInsertion();
  }, { signal });
  const activationKey = (event: KeyboardEvent) => event.key === 'Enter' || event.code === 'NumpadEnter' ? 'Enter' :
    event.key === ' ' || event.key === 'Spacebar' ? 'Space' : null;
  let pressed: ReturnType<typeof activationKey> = null;
  doc.addEventListener('keydown', event => {
    const key = activationKey(event);
    if (!key) return;
    const inside = root.isConnected && event.target instanceof Node && root.contains(event.target);
    if ((event.repeat && (inside || pressed === key)) || (inside && event.isComposing)) {
      event.preventDefault(); event.stopPropagation();
    } else if (inside) pressed = key;
  }, { capture: true, signal });
  doc.addEventListener('keyup', event => { if (activationKey(event) === pressed) pressed = null; }, { signal });
  doc.defaultView?.addEventListener('blur', () => { pressed = null; cancelInsertion(); }, { signal });
  doc.addEventListener('visibilitychange', () => { if (doc.hidden) cancelInsertion(); }, { signal });
  doc.addEventListener('wheel', cancelInsertion, { capture: true, passive: true, signal });
  doc.addEventListener('selectionchange', () => {
    if (applying && doc.getSelection()?.isCollapsed === false) cancelInsertion();
  }, { signal });

  function heading(label: string) {
    const node = text('h3', label); node.id = 'earlier-letter-heading'; node.tabIndex = -1; return node;
  }
  function list() {
    const rows = doc.createElement('ul'); rows.className = 'earlier-letter-rows'; return rows;
  }
  function row(rows: HTMLUListElement, control: HTMLButtonElement, detail?: string) {
    const item = doc.createElement('li'); item.append(control);
    if (detail) item.append(text('small', detail));
    rows.append(item);
  }
  function open() {
    if (!panel.hidden || !editor.available()) return;
    letters = emptyPage(); revisions = emptyPage(); selectedSource = undefined;
    panel.hidden = false; opener.hidden = true; opener.setAttribute('aria-expanded', 'true');
    showLetters(true);
  }
  function stage(title: HTMLHeadingElement, ...nodes: HTMLElement[]) {
    reader.cancelPending();
    ++generation; busy = applying = false; updateApply = undefined;
    status.textContent = ''; content.replaceChildren(title, ...nodes); title.focus();
  }
  function showLetters(load: boolean) {
    const title = heading('Earlier cover letters in this goal'), rows = list();
    const more = button('More earlier letters', () => { void page(); });
    const retry = button('Try again', () => { void page(); }); retry.hidden = true;
    stage(title, rows, more, retry);
    for (const letter of letters.rows) append(letter);
    more.hidden = !letters.started || letters.before === null;
    if (load) void page();
    else if (!letters.rows.length) reportEmpty();

    function append(letter: MaterialReview) {
      row(rows, button(`Choose letter · ${posting(letter)} · Original ${letter.operation.operationId}`, () => showRevisions(letter, true)),
        `Review SHA-256 ${letter.operation.reviewDigest}`);
    }
    function reportEmpty() {
      status.textContent = letters.before === null ? 'No earlier cover letters were found for this goal.' :
        'No eligible earlier letters were found on these pages. You can read more.';
    }
    async function page() {
      if (busy) return;
      const ticket = ++generation; busy = true;
      more.setAttribute('aria-disabled', 'true'); retry.setAttribute('aria-disabled', 'true');
      status.textContent = 'Checking this letter…';
      const eligible = await editor.check().catch(() => false);
      if (!owns(ticket)) return;
      if (!eligible) { failed('The empty destination could not be confirmed.'); return; }
      status.textContent = 'Reading earlier cover letters…';
      const response = await reader.list(letters.before).catch(() => null);
      if (!owns(ticket)) return;
      if (!response) { failed(reader.needsLaterVersion?.() ? laterVersionWords : 'Earlier cover letters could not be confirmed.'); return; }
      const focus = doc.activeElement === more || doc.activeElement === retry;
      busy = false; letters.started = true; letters.before = response.nextBefore;
      const first = rows.children.length;
      letters.rows.push(...response.letters); response.letters.forEach(append);
      more.hidden = letters.before === null; retry.hidden = true;
      more.removeAttribute('aria-disabled'); retry.removeAttribute('aria-disabled');
      if (letters.rows.length) status.textContent = '';
      else reportEmpty();
      if (focus) (rows.children[first]?.querySelector('button') ?? (more.hidden ? title : more)).focus();
    }
    function failed(message: string) {
      const focus = doc.activeElement === more;
      busy = false; more.hidden = true; retry.hidden = false;
      more.removeAttribute('aria-disabled'); retry.removeAttribute('aria-disabled');
      status.textContent = message;
      if (focus) retry.focus();
    }
  }

  function showRevisions(source: MaterialReview, load: boolean) {
    if (load) { selectedSource = source; revisions = emptyPage(); }
    const title = heading('Saved wording revisions'), rows = list();
    const identity = text('p', `Earlier vacancy · ${posting(source)} · Original ${source.operation.operationId}`);
    const digest = text('small', `Review SHA-256 ${source.operation.reviewDigest}`);
    const more = button('Earlier revisions', () => { void page(); });
    const retry = button('Try again', () => { void page(); }); retry.hidden = true;
    const back = button('Back to earlier letters', () => showLetters(false));
    stage(title, identity, digest, rows, more, retry, back);
    for (const choice of revisions.rows) append(choice);
    more.hidden = !revisions.started || revisions.before === null;
    if (load) void page();

    function append(choice: EarlierLetterChoice) {
      const revision = choice.revision;
      row(rows, button(`Revision ${revision.ordinal} · ${revision.savedAt} · ${revision.id}`, () => showChoice(choice)));
    }
    async function page() {
      if (busy || selectedSource !== source) return;
      const ticket = ++generation; busy = true;
      more.setAttribute('aria-disabled', 'true'); retry.setAttribute('aria-disabled', 'true');
      status.textContent = 'Reading saved wording revisions…';
      const response = await reader.revisions(source, revisions.before).catch(() => null);
      if (!owns(ticket)) return;
      if (!response || response.choices.some(choice => !sameLetterOperation(choice.source.operation, source.operation) ||
          !validLetterRevision(choice.revision, source.operation) || !validWording(choice.input.wording) ||
          choice.input.expectedParent !== choice.revision.parent || changedLetterSlots(choice.input.wording, choice.revision.wording).length)) {
        const focus = doc.activeElement === more;
        busy = false; more.hidden = true; retry.hidden = false;
        more.removeAttribute('aria-disabled'); retry.removeAttribute('aria-disabled');
        status.textContent = reader.needsLaterVersion?.() ? laterVersionWords : 'Saved wording revisions could not be confirmed.';
        if (focus) retry.focus();
        return;
      }
      const focus = doc.activeElement === more || doc.activeElement === retry;
      busy = false; revisions.started = true; revisions.before = response.nextBefore;
      const first = rows.children.length;
      revisions.rows.push(...response.choices); response.choices.forEach(append);
      more.hidden = revisions.before === null; retry.hidden = true;
      more.removeAttribute('aria-disabled'); retry.removeAttribute('aria-disabled');
      status.textContent = revisions.rows.length ? '' : revisions.before === null ? 'No saved wording revisions were found for this letter.' :
        'No saved wording revisions were found on these pages. You can read earlier revisions.';
      if (focus) (rows.children[first]?.querySelector('button') ?? (more.hidden ? title : more)).focus();
    }
  }

  function showChoice(choice: EarlierLetterChoice) {
    const { source, revision } = choice;
    const title = heading('Review earlier wording');
    const identity = text('p', `Earlier vacancy · ${posting(source)} · Original ${source.operation.operationId}`);
    const digest = text('small', `Review SHA-256 ${source.operation.reviewDigest}`);
    const exact = text('p', `Revision ${revision.ordinal} · ${revision.savedAt} · ${revision.id}`);
    const warning = text('p', 'Names and claims may refer to a different employer. Review these words before using them. They remain editable wording, separate from your confirmed facts.');
    const group = doc.createElement('fieldset'); group.append(text('legend', 'Sections to use'));
    const selected = new Map<LetterSlot, HTMLInputElement>();
    for (const slot of Object.keys(letterSlots) as LetterSlot[]) {
      if (!revision.wording[slot].trim()) continue;
      const section = doc.createElement('div'); section.className = 'earlier-letter-section';
      const label = doc.createElement('label'), box = doc.createElement('input'); box.type = 'checkbox';
      selected.set(slot, box); label.append(box, doc.createTextNode(`Use this ${letterSlots[slot].toLowerCase()}`));
      const words = text('p', revision.wording[slot]); words.className = 'profile-text';
      section.append(label, words); group.append(section);
      box.addEventListener('change', () => { cancelInsertion(); updateSelection(); });
    }
    const apply = button('Use selected wording', () => { void insert(); }, true);
    const back = button('Back to revisions', () => { if (selectedSource) showRevisions(selectedSource, false); });
    stage(title, identity, digest, exact, warning, group, apply, back);
    updateApply = updateSelection; updateSelection();

    function updateSelection() {
      apply.setAttribute('aria-disabled', String(busy || ![...selected.values()].some(box => box.checked)));
    }
    async function insert() {
      if (busy || !editor.available()) return;
      const chosen: Partial<LetterWording> = {};
      for (const [slot, box] of selected) if (box.checked) chosen[slot] = revision.wording[slot];
      if (!Object.keys(chosen).length) return;
      const ticket = ++generation; busy = applying = true; applyFocus = doc.activeElement;
      updateSelection(); status.textContent = 'Checking the selected earlier wording…';
      const sourceConfirmed = await reader.recheck(choice).catch(() => false);
      if (!owns(ticket)) return;
      if (!sourceConfirmed) {
        failed(reader.needsLaterVersion?.() ? laterVersionWords : 'The selected earlier wording could not be confirmed.');
        return;
      }
      status.textContent = 'Checking the empty destination…';
      const targetConfirmed = await editor.check().catch(() => false);
      if (!owns(ticket)) return;
      if (!targetConfirmed) { failed('The empty destination could not be confirmed.'); return; }
      if (doc.activeElement !== applyFocus || [...selected].some(([slot, box]) => box.checked !== (slot in chosen))) {
        cancelInsertion(); return;
      }
      close(false);
      editor.insert(chosen);
    }
    function failed(message: string) {
      busy = applying = false; status.textContent = message; updateSelection();
    }
  }
  return { root, update, interrupt };
}
