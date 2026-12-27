import './saved-vacancy-sources.css';
import type { Invoke } from './local-goals';
import { sourceFields, type SourceDefinition, type SourceInput } from './native-vacancy-source-trial';
import {
  createSavedSourceLibrary, rulesKey, validRole, type SavedSource, type SourceLibraryInput, type SourceLibraryResult,
} from './native-saved-vacancy-sources';
import { focusWithoutMovingReadingPosition, focusWorkspaceControl, revealWorkspaceControl } from './workspace-focus';

type TrialControls = {
  draft: () => string;
  hasWork: () => boolean;
  use: (definition: SourceDefinition) => void;
};

const fieldNames = { id: 'Opening ID', title: 'Title', employer: 'Employer', location: 'Location', status: 'Status' };

export function mountSavedSources(section: HTMLElement, trial: TrialControls, signal: AbortSignal, call?: Invoke) {
  const request = createSavedSourceLibrary(call);
  const doc = section.ownerDocument;
  const panel = doc.createElement('details');
  panel.className = 'saved-sources';
  panel.innerHTML = `
    <summary>Saved definitions</summary>
    <p class="hint">These rules check examples you paste. No account or connection is needed.</p>
    <div class="saved-source-tools">
      <div class="field">
        <label for="saved-source-search">Find by name, platform or role</label>
        <input id="saved-source-search" type="search" autocomplete="off" spellcheck="false">
      </div>
      <button type="button" class="button button-secondary" data-action="refresh-saved-sources">Refresh</button>
    </div>
    <p class="saved-source-notice" hidden></p>
    <p class="saved-source-notice saved-source-update" hidden></p>
    <div class="saved-source-items"></div>`;
  section.querySelector('.source-trial-modes')!.before(panel);
  const recovery = doc.createElement('p');
  recovery.className = 'saved-source-notice';
  recovery.hidden = true;
  panel.after(recovery);
  const search = panel.querySelector<HTMLInputElement>('input')!;
  const refresh = panel.querySelector('button')!;
  const notice = panel.querySelector<HTMLElement>('.saved-source-notice')!;
  const update = panel.querySelector<HTMLElement>('.saved-source-update')!;
  const items = panel.querySelector<HTMLElement>('.saved-source-items')!;
  let entries: SavedSource[] | undefined;
  const displayed = new Map<string, { key: string; article: HTMLElement; position: (index: number) => void }>();
  let listWarning = '';
  let prompt: HTMLElement | undefined;
  let pending: SourceLibraryInput['operation'] | undefined;
  let needsRefresh = false;
  let revision = 0;
  let reading = 0;
  let queuedList = false;
  let savedOutsideList = false;
  let held: string | undefined;

  function node<K extends keyof HTMLElementTagNameMap>(tag: K, text = '', className = '') {
    const element = doc.createElement(tag);
    if (text) element.textContent = text;
    if (className) element.className = className;
    return element;
  }
  function announce(status: HTMLElement, text: string) {
    status.setAttribute('role', 'status');
    status.hidden = false;
    status.textContent = text;
  }
  function showAvailability() {
    for (const control of section.querySelectorAll<HTMLButtonElement>('.saved-sources button, .save-checked-source button')) {
      if (pending || (needsRefresh && control !== refresh)) control.setAttribute('aria-disabled', 'true');
      else control.removeAttribute('aria-disabled');
    }
  }
  function button(label: string, action: string, run: (control: HTMLButtonElement) => void, primary = false) {
    const control = node('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    control.type = 'button';
    control.dataset.action = action;
    control.addEventListener('click', () => {
      if (!control.isConnected || signal.aborted || pending || needsRefresh) return;
      if (doc.activeElement !== control) focusWithoutMovingReadingPosition(control);
      run(control);
    });
    return control;
  }

  // A held activation must not confirm the next question or type into a newly opened trial.
  doc.addEventListener('keydown', event => {
    if (event.key !== 'Enter' && event.key !== ' ') return;
    if (held === event.key && event.repeat) { event.preventDefault(); return; }
    const target = event.target;
    if (target instanceof HTMLElement && section.contains(target) &&
        target.matches('.saved-sources button, .saved-sources summary, .save-checked-source button')) {
      if (event.repeat) event.preventDefault();
      else held = event.key;
    }
  }, { signal, capture: true });
  doc.addEventListener('keyup', event => { if (held === event.key) held = undefined; }, { signal, capture: true });
  doc.defaultView!.addEventListener('blur', () => { held = undefined; }, { signal });
  section.addEventListener('focusin', event => {
    const target = event.target;
    if (target instanceof HTMLElement && target.closest('.saved-sources, .save-checked-source')) {
      revealWorkspaceControl(target, target.closest('.field, .saved-source-decision'));
    }
  }, { signal });

  async function visit(input: SourceLibraryInput, status: HTMLElement, progress: string) {
    pending = input.operation;
    showAvailability();
    announce(status, progress);
    const reply = await request(input);
    pending = undefined;
    if (signal.aborted || !section.isConnected) return;
    if (reply.state === 'unconfirmed' || reply.state === 'stale') needsRefresh = true;
    showAvailability();
    return reply;
  }
  function explanation(result: SourceLibraryResult) {
    switch (result.state) {
      case 'invalid': return 'Check the source again with a complete sample and a valid role.';
      case 'stale': return 'This saved definition changed or was removed. Refresh Saved definitions before choosing again.';
      case 'unconfirmed': return 'Kareero could not confirm the change. Refresh Saved definitions to check what is on this device.';
      case 'full': return 'You have 100 saved definitions. Remove one before saving another.';
      default: return 'Saved definitions are unavailable. Try Refresh. You can still check examples below.';
    }
  }

  function cancelPrompt() {
    prompt?.remove();
    prompt = undefined;
  }
  function confirm(origin: HTMLButtonElement, entry: SavedSource, remove: boolean, accept: (control: HTMLButtonElement) => void) {
    cancelPrompt();
    const question = node('div', '', 'saved-source-decision');
    const operation = remove ? 'removal' : 'replacement';
    const name = entry.definition.name + ' · v' + entry.definition.version + ' · ' + description(entry);
    const message = node('p', remove
      ? 'Remove “' + name + '” from this device? This leaves your current trial unchanged.'
      : 'Use “' + name + '” instead? This will clear your current definition, sample pages and result.');
    message.id = 'saved-source-question';
    const actions = node('div', '', 'actions');
    const cancel = button('Cancel', 'cancel-source-' + operation, () => {
      cancelPrompt();
      focusWorkspaceControl(origin);
    });
    const approve = button(remove ? 'Remove definition' : 'Replace current trial', 'confirm-source-' + operation, control => {
      if (prompt === question) accept(control);
    }, true);
    for (const control of [cancel, approve]) control.setAttribute('aria-describedby', message.id);
    actions.append(cancel, approve);
    question.append(message, actions);
    prompt = question;
    origin.closest('article')!.append(question);
    focusWorkspaceControl(cancel, question);
  }

  function description(entry: SavedSource) {
    const source = entry.definition;
    const origin = entry.mode === 'create' ? 'Created on this device' : 'Supplied definition';
    return origin + ' · ' + source.platform + (entry.role ? ' · ' + entry.role : '');
  }

  function warnAboutList(message: string) {
    if (needsRefresh) listWarning = message;
    if (needsRefresh && !panel.open) {
      notice.hidden = true;
      announce(recovery, message);
    } else announce(notice, message);
  }

  function renderEntries() {
    cancelPrompt();
    if (!entries) return;
    items.querySelector(':scope > .hint')?.remove();
    const filter = search.value.trim().toLowerCase();
    const matches = entries.filter(({ definition, role }) =>
      [definition.name, definition.platform, role].some(value => value.toLowerCase().includes(filter)));
    // Refresh and removal may finish after a reader has moved to a different
    // mapping. Keep its actual nodes, text selection and disclosure state.
    const retained = new Map(matches.map(entry => [entry.id, rulesKey(entry)]));
    for (const [id, row] of displayed) {
      if (row.key === retained.get(id)) continue;
      row.article.remove();
      displayed.delete(id);
    }
    if (!matches.length) {
      if (savedOutsideList) return;
      items.append(node('p', entries.length ? 'No matching definitions. Try another name, platform or role.'
        : 'No definitions saved yet. Check a sample below, then choose Save definition.', 'hint'));
      return;
    }
    for (const [rank, entry] of matches.entries()) {
      if (displayed.has(entry.id)) continue;
      let index = rank;
      const source = entry.definition;
      const article = node('article');
      const heading = node('h3', source.name);
      heading.id = 'saved-source-title-' + entry.id;
      article.setAttribute('aria-labelledby', heading.id);
      const version = node('span', 'v' + source.version, 'saved-version');
      const title = node('div', '', 'saved-source-title');
      title.append(heading, version);
      const origin = node('p', description(entry), 'saved-source-origin');
      const mapping = node('details', '', 'saved-source-mapping');
      mapping.append(node('summary', 'Publisher and field mapping'),
        node('p', (entry.mode === 'create' ? 'Local generator · ' : 'Unverified publisher · ') + source.publisher));
      const fields = node('dl', '', 'source-trial-facts source-trial-mapping');
      for (const field of sourceFields) {
        const pair = node('div');
        pair.append(node('dt', fieldNames[field]), node('dd', source.fields[field]));
        fields.append(pair);
      }
      mapping.append(fields);
      const actions = node('div', '', 'actions');
      const use = button('Use definition', 'use-saved-source', control => {
        const before = trial.draft();
        const generation = revision;
        const open = (pressed: HTMLButtonElement) => void openEntry(entry, pressed, before, generation);
        if (trial.hasWork()) confirm(control, entry, false, open);
        else open(control);
      }, true);
      const remove = button('Remove', 'remove-saved-source', control => {
        confirm(control, entry, true, pressed => void removeEntry(entry, index, pressed));
      });
      function position(next: number) {
        index = next;
        const identity = [source.name, 'version ' + source.version, description(entry), 'item ' + (index + 1)].join(', ');
        use.setAttribute('aria-label', 'Use definition, ' + identity);
        remove.setAttribute('aria-label', 'Remove, ' + identity);
      }
      displayed.set(entry.id, { key: rulesKey(entry), article, position });
      actions.append(use, remove);
      article.append(title, origin, mapping, actions);
      items.insertBefore(article, items.children.item(rank));
    }
    for (const row of displayed.values()) {
      row.position(Array.prototype.indexOf.call(items.children, row.article));
    }
    showAvailability();
  }

  async function load() {
    if (pending) return;
    cancelPrompt();
    const result = await visit({ operation: 'list' }, notice, 'Reading saved definitions…');
    if (!result) return;
    if (result.state !== 'listed') {
      if (entries) needsRefresh = true;
      showAvailability();
      warnAboutList(explanation(result));
      return;
    }
    entries = result.entries;
    savedOutsideList = false;
    update.hidden = true;
    update.textContent = '';
    needsRefresh = false;
    listWarning = '';
    recovery.hidden = true;
    recovery.textContent = '';
    for (const previous of section.querySelectorAll<HTMLElement>('[data-library-refresh]')) {
      previous.hidden = true;
      previous.removeAttribute('data-library-refresh');
    }
    renderEntries();
    showAvailability();
    announce(notice, entries.length === 1 ? '1 saved definition' : entries.length + ' saved definitions');
  }

  async function openEntry(entry: SavedSource, control: HTMLElement, before: string, generation: number) {
    if (trial.draft() !== before || revision !== generation) {
      cancelPrompt();
      announce(notice, 'Your trial changed. Choose a definition again to replace it.');
      return;
    }
    const original = control.closest('article')?.querySelector<HTMLButtonElement>('[data-action="use-saved-source"]');
    const intent = new AbortController();
    const retire = () => { reading++; };
    const watch = { signal: intent.signal, capture: true, passive: true };
    const claim = reading;
    const window = doc.defaultView!;
    const start = [window.scrollX, window.scrollY];
    for (const event of ['wheel', 'touchmove', 'pointerdown', 'select', 'scroll']) {
      doc.addEventListener(event, retire, watch);
    }
    doc.addEventListener('selectionchange', () => { if (!doc.getSelection()?.isCollapsed) retire(); }, watch);
    doc.addEventListener('visibilitychange', retire, watch);
    window.addEventListener('blur', retire, watch);
    signal.addEventListener('abort', () => intent.abort(), { signal: intent.signal, once: true });
    const result = await visit({ operation: 'open', entry }, notice, 'Checking the saved definition…');
    intent.abort();
    if (!result) return;
    const focused = control.isConnected && panel.open && doc.activeElement === control;
    const owns = focused && claim === reading && !doc.hidden && start[0] === window.scrollX && start[1] === window.scrollY;
    cancelPrompt();
    if (focused && !owns && !control.isConnected && original?.isConnected) focusWithoutMovingReadingPosition(original);
    if (result.state !== 'opened') {
      warnAboutList(explanation(result));
      if (owns) focusWorkspaceControl(refresh, notice);
      return;
    }
    if (!owns || revision !== generation || trial.draft() !== before) {
      announce(notice, 'Your trial is unchanged. Choose the saved definition again when ready.');
      return;
    }
    panel.open = false;
    notice.hidden = true;
    trial.use(result.entry.definition);
  }

  async function removeEntry(entry: SavedSource, index: number, control: HTMLElement) {
    const result = await visit({ operation: 'remove', entry }, notice, 'Removing definition…');
    if (!result) return;
    const owns = control.isConnected && panel.open && doc.activeElement === control;
    cancelPrompt();
    if (result.state !== 'removed') {
      warnAboutList(explanation(result));
      if (owns) focusWorkspaceControl(refresh, notice);
      return;
    }
    entries = entries?.filter(row => row.id !== result.id);
    renderEntries();
    announce(notice, 'Removed “' + entry.definition.name + '” from this device.');
    if (owns) {
      const buttons = items.querySelectorAll<HTMLButtonElement>('[data-action="use-saved-source"]');
      focusWorkspaceControl(buttons[Math.min(index, buttons.length - 1)] ?? search);
    }
  }

  panel.addEventListener('toggle', () => {
    if (!panel.open) {
      cancelPrompt();
      queuedList = false;
      if (listWarning && recovery.textContent !== listWarning) {
        notice.hidden = true;
        announce(recovery, listWarning);
      }
      reading++;
    } else if (!needsRefresh) {
      if (pending === 'save') queuedList = true;
      else if (!entries || savedOutsideList) void load();
    }
  }, { signal });
  refresh.addEventListener('click', () => void load(), { signal });
  search.addEventListener('input', renderEntries, { signal });

  function offerSave(target: HTMLElement, input: SourceInput, expected: SourceDefinition) {
    const form = node('div', '', 'save-checked-source');
    const field = node('div', '', 'field');
    const label = node('label', 'Role (optional)');
    label.htmlFor = 'saved-source-role';
    const role = node('input');
    role.id = label.htmlFor;
    role.autocomplete = 'off';
    role.setAttribute('aria-describedby', 'saved-source-boundary');
    field.append(label, role);
    const hint = node('p', 'Only the rules, their origin and your role label are saved on this device. Sample pages and openings stay out of the library.', 'hint');
    hint.id = 'saved-source-boundary';
    const status = node('p', '', 'saved-source-notice');
    status.hidden = true;
    const before = trial.draft();
    const generation = revision;
    role.addEventListener('input', () => {
      reading++;
      role.removeAttribute('aria-invalid');
      if (!pending && !needsRefresh) status.hidden = true;
      if (prompt?.querySelector('[data-action="confirm-source-replacement"]')) cancelPrompt();
    });
    const save = button('Save definition', 'save-source-definition', async control => {
      if (before !== trial.draft() || generation !== revision) {
        announce(status, 'Your trial changed. Check the sample again before saving.');
        return;
      }
      const value = role.value.trim();
      if (!validRole(value)) {
        role.setAttribute('aria-invalid', 'true');
        announce(status, 'Use up to 80 characters for the role, on one line.');
        focusWorkspaceControl(role, status);
        return;
      }
      role.removeAttribute('aria-invalid');
      const result = await visit({ operation: 'save', trial: input, expected, role: value }, status, 'Saving definition…');
      if (!result) return;
      if (result.state === 'saved' && entries && !entries.some(row => row.id === result.entry.id)) {
        // A save confirms the entry, but only a list reply gives its position.
        // Leave the current rows in place until the reader asks for that list.
        savedOutsideList = true;
        items.querySelector(':scope > .hint')?.remove();
        notice.hidden = true;
        announce(update, 'A definition was saved. Refresh to see the current list.');
      }
      const current = revision === generation && status.isConnected && role.value.trim() === value;
      const message = result.state === 'saved' ? (result.created ? 'Definition saved on this device.' : 'This definition is already saved.') : explanation(result);
      if (current) {
        if (needsRefresh) status.dataset.libraryRefresh = '';
        announce(status, message);
        if (doc.activeElement === control) revealWorkspaceControl(control, status);
      } else {
        if (status.isConnected) status.hidden = true;
        announce(recovery, 'Earlier check · ' + expected.name + ' · ' + message);
      }
      const showList = queuedList && panel.open && !needsRefresh && (!entries || savedOutsideList);
      queuedList = false;
      if (showList) void load();
    });
    const row = node('div', '', 'saved-source-tools');
    row.append(field, save);
    form.append(hint, row, status);
    target.append(form);
    if (pending || needsRefresh) save.setAttribute('aria-disabled', 'true');
    if (needsRefresh) {
      status.dataset.libraryRefresh = '';
      announce(status, 'Refresh Saved definitions before saving again.');
    }
  }

  return {
    offerSave,
    changed() {
      if (needsRefresh && !recovery.textContent) {
        announce(recovery, 'Refresh Saved definitions to check what is on this device before saving again.');
      }
      revision++;
      if (prompt && prompt.querySelector('[data-action="confirm-source-replacement"]')) cancelPrompt();
    },
  };
}
