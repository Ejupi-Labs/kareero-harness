import { invoke } from '@tauri-apps/api/core';
import { isGoalId } from './local-goals';
import { trimUnicodeWhitespace } from './unicode-whitespace';

/** The fields as a person types them. An absent saved value is an empty one. */
export interface ContactDetails { name: string; email: string; phone: string; place: string; lines: string[] }
/** What stands between Kareero and the file, where the system tells it apart. */
type Cause = 'disk_full' | 'no_permission' | 'in_the_way';
export type SavedContactDetails =
  | { state: 'none' }
  | { state: 'saved'; revision: string; details: ContactDetails }
  /** `replaces` names the damaged file. Without it the file could not be opened. */
  | { state: 'unreadable'; replaces: string | null; cause?: Cause };
export interface ContactDetailsSave { requestId: string; replaces: string | null; details: ContactDetails }
type FieldName = 'name' | 'email' | 'phone' | 'place' | 'line1' | 'line2' | 'line3';
type RefusedField = FieldName | 'together';
export type ContactDetailsResult =
  | { outcome: 'saved'; revision: string; details: ContactDetails }
  | { outcome: 'refused'; code: 'changed' | 'not_written' | 'outcome_unknown'; cause?: Cause }
  | { outcome: 'refused'; code: 'validation'; field: RefusedField };
export interface ContactDetailsAdapter {
  /** Null when the desktop gave no answer which can be relied on. */
  read(): Promise<SavedContactDetails | null>;
  save(input: ContactDetailsSave): Promise<ContactDetailsResult>;
}

const names: FieldName[] = ['name', 'email', 'phone', 'place', 'line1', 'line2', 'line3'];
const limits: Record<FieldName, number> = { name: 150, email: 254, phone: 60, place: 150, line1: 200, line2: 200, line3: 200 };
const contactLimit = 600;
const hidden = /[\p{Cc}\u2028\u2029\u202a-\u202e\u2066-\u2069\ufffe\uffff]/u;
const empty = (): ContactDetails => ({ name: '', email: '', phone: '', place: '', lines: ['', '', ''] });
const valueOf = (details: ContactDetails, field: FieldName) =>
  field === 'name' || field === 'email' || field === 'phone' || field === 'place' ? details[field] : details.lines[Number(field.slice(4)) - 1] ?? '';
const setValue = (details: ContactDetails, field: FieldName, value: string) => {
  if (field === 'name' || field === 'email' || field === 'phone' || field === 'place') details[field] = value;
  else details.lines[Number(field.slice(4)) - 1] = value;
};
const invisible = /^[\p{White_Space}\p{Default_Ignorable_Code_Point}\u2800]*$/u;
/** Whether a reader would see any of it. The native side follows the same rule. */
export const visibleValue = (value: string) => !invisible.test(value);
/** What a save would keep: trimmed values which show something, without absent free lines. */
function kept(details: ContactDetails): ContactDetails {
  const trim = (value: string) => visibleValue(value) ? trimUnicodeWhitespace(value) : '';
  return { name: trim(details.name), email: trim(details.email), phone: trim(details.phone), place: trim(details.place),
    lines: details.lines.map(trim).filter(Boolean) };
}
const same = (a: ContactDetails, b: ContactDetails) => JSON.stringify(kept(a)) === JSON.stringify(kept(b));
const causes: Cause[] = ['disk_full', 'no_permission', 'in_the_way'];
const editable = (details: ContactDetails): ContactDetails => ({ ...details, lines: [0, 1, 2].map(i => details.lines[i] ?? '') });

export function refusedField(details: ContactDetails): { field: RefusedField; reason: 'long' | 'hidden' } | null {
  for (const field of names) {
    const value = trimUnicodeWhitespace(valueOf(details, field));
    if (hidden.test(value)) return { field, reason: 'hidden' };
    if ([...value].length > limits[field]) return { field, reason: 'long' };
  }
  const { email, phone, place, lines } = kept(details);
  const contact = [email, phone, place, ...lines].filter(Boolean);
  return [...contact.join('\n')].length > contactLimit ? { field: 'together', reason: 'long' } : null;
}

const object = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const only = (v: Record<string, unknown>, allowed: string[]) => Object.keys(v).every(key => allowed.includes(key));
function parseDetails(v: unknown): ContactDetails | null {
  if (!object(v) || !only(v, ['name', 'email', 'phone', 'place', 'lines']) || !Array.isArray(v.lines) || v.lines.length > 3) return null;
  const optional = [v.name, v.email, v.phone, v.place];
  if (!optional.every(value => value === undefined || typeof value === 'string') || !v.lines.every(line => typeof line === 'string')) return null;
  const [name = '', email = '', phone = '', place = ''] = optional as (string | undefined)[];
  return { name, email, phone, place, lines: [...v.lines] as string[] };
}
function parseSaved(v: unknown): SavedContactDetails | null {
  if (!object(v)) return null;
  if (v.state === 'none') return only(v, ['state']) ? { state: 'none' } : null;
  if (v.state === 'unreadable') {
    const cause = causes.find(known => known === v.cause);
    return only(v, ['state', 'replaces', 'cause']) && (v.cause === undefined || cause) && (v.replaces === null || typeof v.replaces === 'string')
      ? { state: 'unreadable', replaces: v.replaces, ...(cause ? { cause } : {}) } : null;
  }
  const details = parseDetails(v.details);
  return v.state === 'saved' && only(v, ['state', 'version', 'revision', 'savedAt', 'details'])
    && v.version === '1' && isGoalId(v.revision) && typeof v.savedAt === 'string' && details
    ? { state: 'saved', revision: v.revision, details } : null;
}

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
export function createContactDetailsAdapter(call: Invoke = invoke): ContactDetailsAdapter {
  return {
    async read() {
      try { return parseSaved(await call('read_contact_details')); } catch { return null; }
    },
    async save(input) {
      const unknown: ContactDetailsResult = { outcome: 'refused', code: 'outcome_unknown' };
      try {
        const saved = parseSaved(await call('save_contact_details', { input }));
        return saved?.state === 'saved' && saved.revision === input.requestId
          ? { outcome: 'saved', revision: saved.revision, details: saved.details } : unknown;
      } catch (error) {
        if (!object(error)) return unknown;
        if (error.code === 'changed' || error.code === 'not_written') {
          const cause = causes.find(known => known === error.cause);
          return { outcome: 'refused', code: error.code, ...(cause ? { cause } : {}) };
        }
        const field = [...names, 'together' as const].find(name => name === error.field);
        return error.code === 'validation' && field ? { outcome: 'refused', code: 'validation', field } : unknown;
      }
    },
  };
}

const escape = (s: string) => s.replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const labels: Record<FieldName, string> = { name: 'Name', email: 'Email', phone: 'Phone', place: 'Place',
  line1: 'Extra line 1', line2: 'Extra line 2', line3: 'Extra line 3' };
const hints: Partial<Record<FieldName, string>> = {
  place: 'For example a town or a region, written as you want an employer to read it.',
  line1: 'The extra lines are for a link, a messenger name or anything else.',
};
const refusalWords = (field: RefusedField, reason: 'long' | 'hidden') => field === 'together'
  ? `Email, phone, place and the extra lines can have ${contactLimit} characters together. Shorten one of them.`
  : reason === 'hidden' ? `${labels[field]} holds a line break, a tab or a hidden control character. Type this field again without it.`
    : `${labels[field]} can have ${limits[field]} characters. Shorten it.`;

const savedWords = 'Contact details saved on this device.';
const changedSinceWords = 'Saved on this device. What you changed since is not saved yet.';
const notWritten = 'Kareero did not save your contact details. What you typed is still here. Try saving again.';
const notWrittenBecause: Record<Cause, string> = {
  disk_full: 'Kareero did not save your contact details because the disk is full. What you typed is still here. Free some space, then save again.',
  no_permission: 'Kareero did not save your contact details because it is not allowed to write in its data folder. What you typed is still here. Give your account permission to write there, then save again.',
  in_the_way: 'Kareero did not save your contact details because something else, such as a folder or a link, stands where one of their files belongs. What you typed is still here. In Kareero’s data folder, move away the folder or link named after your contact details, then save again.',
};
const notOpened = 'Kareero could not open your saved contact details. Nothing was changed.';
const notOpenedBecause: Record<Cause, string> = {
  disk_full: 'The disk is full. Free some space, then try again.',
  no_permission: 'Kareero is not allowed to read them. Give your account permission to read the file in Kareero’s data folder, then try again.',
  in_the_way: 'Something else, such as a folder or a link, stands where their file belongs. In Kareero’s data folder, move away the folder or link named after your contact details, then try again.',
};
const unconfirmed = 'Kareero could not confirm that your contact details were saved. What you typed is still here. Save again to make sure.';

const ownSaveArrived = 'Your earlier save did arrive. What you typed since differs from it and is not saved yet.';
const maySaveStillStand = 'The last save may already have taken effect. Discarding removes what you typed here and does not undo saved contact details.';

type Options = { adapter: ContactDetailsAdapter; makeId: () => string; deadlineMs: number; onBack: () => void;
  /** The person dropped what was typed. `dropped` says whether anything differed from the saved details,
      and `saveMayStand` that an unconfirmed save may still have written it. */
  onDiscard: (dropped: boolean, saveMayStand?: true) => void;
  /** The unsaved state of the fields may differ from what another page last showed. */
  onChange?: () => void; announce?: (message: string) => void };

/** What is said after typed details were discarded; nothing when there is nothing to tell. */
export function discardedWords(dropped: boolean, saveMayStand: boolean): string {
  if (saveMayStand) return `${dropped ? 'What you typed was discarded. ' : ''}The last save may still have taken effect. Open Name and contact details to see what is saved.`;
  return dropped ? 'Your unsaved changes to the contact details were discarded.' : '';
}

/** One page of fields. What is typed outlives the page, until it is saved or dropped by the person. */
export function createContactDetailsPage(options: Options) {
  let container: HTMLElement | null = null;
  /** The way back while the page stands over a document instead of in Career profile. */
  let away: ((said?: string) => void) | undefined;
  let read: 'loading' | 'ready' | 'failed' = 'loading';
  let draft = empty();
  let base = empty();
  let replaces: string | null = null;
  let damaged = false;
  let saving = false;
  /** No answer told whether the last save took effect, and nothing has told since. */
  let unconfirmedSave = false;
  /** What this page sent with the saves which got no answer, by their request. */
  const unanswered = new Map<string, ContactDetails>();
  let asking = false;
  /** Saved details which differ from the ones these fields were opened on. */
  let elsewhere: { details: ContactDetails | null; replaces: string | null } | null = null;
  let message = '';
  let unopened: Cause | undefined;
  let problem: { field: RefusedField; words: string } | null = null;
  let sequence = 0;

  const unsaved = () => saving || read === 'ready' && !same(draft, base);
  const within = <T>(work: Promise<T>, late: T) => new Promise<T>(resolve => {
    const timer = setTimeout(() => resolve(late), options.deadlineMs);
    void work.then(resolve, () => resolve(late)).finally(() => clearTimeout(timer));
  });
  const say = (words: string) => { message = words; if (container) options.announce?.(words); };
  const action = (words: string, name: string, secondary = true) =>
    `<button type="button" class="button ${secondary ? 'button-secondary' : 'button-primary'}" data-contact-action="${name}" data-contact-focus="${name}">${words}</button>`;

  function fieldMarkup(name: FieldName) {
    const refused = problem?.field === name;
    const described = [hints[name] ? `contact-${name}-hint` : '', refused ? `contact-${name}-error` : ''].filter(Boolean).join(' ');
    return `<div class="field"><label for="contact-${name}">${labels[name]}</label>${hints[name] ? `<p class="hint" id="contact-${name}-hint">${hints[name]}</p>` : ''}<input id="contact-${name}" type="text" dir="auto" autocomplete="off" spellcheck="false" data-contact-field="${name}" data-contact-focus="${name}"${described ? ` aria-describedby="${described}"` : ''}${refused ? ' aria-invalid="true"' : ''}>${refused ? `<p class="field-error" id="contact-${name}-error">${escape(problem!.words)}</p>` : ''}</div>`;
  }

  function elsewhereMarkup() {
    if (!elsewhere) return '';
    const details = elsewhere.details && kept(elsewhere.details);
    const values = details ? [details.name, details.email, details.phone, details.place, ...details.lines].filter(Boolean) : [];
    const shown = !elsewhere.details ? '<p>The saved file is damaged now.</p>'
      : values.length ? `<p>Saved now:</p><ul>${values.map(value => `<li class="profile-text"><bdi dir="auto">${escape(value)}</bdi></li>`).join('')}</ul>`
        : '<p>No contact details are saved now.</p>';
    return `<div class="feedback">${shown}<div class="actions">${action('Save what I typed instead', 'replace')}${action('Drop what I typed and show the saved details', 'take-saved')}</div></div>`;
  }

  function render(focus?: string) {
    if (!container) return;
    const active = container.ownerDocument.activeElement;
    const owned = active instanceof HTMLElement && container.contains(active) ? active.dataset.contactFocus : undefined;
    const selection = active instanceof HTMLInputElement && owned ? [active.selectionStart, active.selectionEnd] as const : null;
    const back = action(away ? 'Back to the document' : 'Back to Career profile', 'back');
    const outcome = message ? `<div class="feedback" tabindex="-1" data-contact-focus="outcome"><p>${escape(message)}</p></div>` : '';
    let body: string;
    if (read === 'loading') body = `<p class="supporting" role="status">Reading your contact details…</p><div class="actions form-actions">${back}</div>`;
    else if (read === 'failed') body = `<div class="feedback"><p>${escape(unopened ? `${notOpened} ${notOpenedBecause[unopened]}` : notOpened)}</p></div><div class="actions form-actions">${action('Try again', 'retry', false)}${back}</div>`;
    else {
      const submit = elsewhere ? '' : `<button type="submit" class="button button-primary" data-contact-focus="save"${saving ? ' aria-disabled="true"' : ''}>${saving ? 'Saving…' : damaged ? 'Replace saved contact details' : 'Save contact details'}</button>`;
      body = `${damaged ? '<div class="feedback"><p>Kareero could not read your saved contact details. The file may be damaged, or saved by a newer version of Kareero. You can type your details again and replace it.</p></div>' : ''}<form id="contact-details-form" novalidate>${names.map(fieldMarkup).join('')}${problem?.field === 'together' ? `<p class="field-error" tabindex="-1" data-contact-focus="together">${escape(problem.words)}</p>` : ''}${outcome}${elsewhereMarkup()}<p class="supporting">Changes you have not saved are kept only while Kareero is open.</p><div class="actions form-actions">${submit}${saving || elsewhere || asking ? '' : action('Discard changes', 'discard')}${back}</div>${asking && !elsewhere ? `<div class="feedback"><p>${maySaveStillStand}</p><div class="actions">${action('Keep what I typed', 'keep')}${action('Discard what I typed', 'confirm-discard')}</div></div>` : ''}</form>`;
    }
    container.innerHTML = `<section class="editor profile" aria-labelledby="contact-details-heading"><h1 id="contact-details-heading" tabindex="-1" data-contact-focus="heading">Name and contact details</h1><p class="intro">Your name and the ways an employer can reach you stay on this device.</p><p class="supporting">Kareero puts them on the CVs and letters it prepares from now on, so they go with each one you send. A field you leave empty is left off.</p><p class="supporting">Every field is optional. Contact details which you write inside a fact are part of that fact and go with it, also to the model which assesses a job.</p>${body}</section>`;
    for (const input of container.querySelectorAll<HTMLInputElement>('[data-contact-field]')) {
      input.value = valueOf(draft, input.dataset.contactField as FieldName);
    }
    const key = focus ?? owned;
    if (!key) return;
    const target = container.querySelector<HTMLElement>(`[data-contact-focus="${key}"]`)
      ?? container.querySelector<HTMLElement>('[data-contact-focus="heading"]');
    target?.focus();
    if (!focus && selection && target instanceof HTMLInputElement && selection[0] !== null && selection[1] !== null) {
      target.setSelectionRange(selection[0], selection[1]);
    }
  }

  async function load() {
    const attempt = ++sequence;
    read = 'loading';
    message = ''; problem = null; elsewhere = null; unconfirmedSave = false; asking = false;
    unanswered.clear();
    render();
    const saved = await within(options.adapter.read(), null);
    if (attempt !== sequence) return;
    if (!saved || saved.state === 'unreadable' && saved.replaces === null) {
      read = 'failed';
      unopened = saved?.state === 'unreadable' ? saved.cause : undefined;
      if (container) options.announce?.(unopened ? `${notOpened} ${notOpenedBecause[unopened]}` : notOpened);
    } else {
      read = 'ready';
      base = saved.state === 'saved' ? editable(saved.details) : empty();
      draft = editable(base);
      replaces = saved.state === 'saved' ? saved.revision : saved.state === 'unreadable' ? saved.replaces : null;
      damaged = saved.state === 'unreadable';
    }
    render();
  }

  function refuse(field: RefusedField, reason: 'long' | 'hidden') {
    problem = { field, words: refusalWords(field, reason) };
    message = '';
    render(field);
    options.announce?.(problem.words);
  }

  function accept(revision: string, details: ContactDetails, sent: ContactDetails) {
    const untouched = same(draft, sent);
    base = editable(details);
    if (untouched) draft = editable(details);
    replaces = revision;
    damaged = false;
    unconfirmedSave = false;
    unanswered.clear();
    say(untouched ? savedWords : changedSinceWords);
  }

  async function save() {
    if (saving || read !== 'ready' || elsewhere) return;
    const refused = refusedField(draft);
    if (refused) { refuse(refused.field, refused.reason); return; }
    let requestId: string;
    try { requestId = options.makeId(); }
    catch { say('Kareero could not prepare a secure request. What you typed is still here.'); render('outcome'); return; }
    const sent = editable(draft);
    saving = true; asking = false; problem = null; message = '';
    // A press can leave the focus nowhere. Hold it on the button, but never take it out of a field.
    const typing = container?.ownerDocument.activeElement;
    render(typing instanceof HTMLInputElement ? undefined : 'save');
    options.onChange?.();
    const result = await within<ContactDetailsResult>(options.adapter.save({ requestId, replaces, details: sent }),
      { outcome: 'refused', code: 'outcome_unknown' });
    let validation: RefusedField | undefined;
    if (result.outcome === 'saved') accept(result.revision, result.details, sent);
    else if (result.code === 'validation') validation = result.field;
    else if (result.code === 'not_written') say(result.cause ? notWrittenBecause[result.cause] : notWritten);
    else {
      // The reply does not tell what is saved now, so ask.
      const saved = await within(options.adapter.read(), null);
      const earlier = saved?.state === 'saved' ? unanswered.get(saved.revision) : undefined;
      // An earlier save of this page which got no answer has arrived since.
      const ownArrived = saved?.state === 'saved' && !!earlier && same(saved.details, earlier);
      if (saved?.state === 'saved' && (saved.revision === requestId ||
          (result.code === 'changed' || ownArrived) && same(saved.details, sent))) {
        accept(saved.revision, saved.details, sent);
      } else {
        if (result.code === 'outcome_unknown') {
          unconfirmedSave = true;
          unanswered.set(requestId, sent);
        }
        const now = !saved ? undefined : saved.state === 'saved' ? saved.revision : saved.state === 'none' ? null : saved.replaces;
        const moved = saved && now !== replaces && !(saved.state === 'unreadable' && saved.replaces === null);
        if (moved) {
          elsewhere = { details: saved.state === 'saved' ? saved.details : saved.state === 'none' ? empty() : null, replaces: now ?? null };
          say(ownArrived ? ownSaveArrived
            : 'Your contact details were changed elsewhere since you opened them. Nothing was replaced and what you typed is still here.');
        } else say(result.code === 'changed' ? notWritten : unconfirmed);
      }
    }
    saving = false;
    const active = container?.ownerDocument.activeElement;
    const waiting = !!container && active instanceof HTMLElement && active.dataset.contactFocus === 'save' && container.contains(active);
    if (validation) refuse(validation, refusedField(sent)?.reason ?? 'long');
    else render(waiting ? 'outcome' : undefined);
    options.onChange?.();
  }

  function onInput(event: Event) {
    const input = event.target;
    if (input instanceof HTMLInputElement && input.dataset.contactField) setValue(draft, input.dataset.contactField as FieldName, input.value);
  }
  function onSubmit(event: Event) {
    if (!(event.target instanceof HTMLFormElement) || event.target.id !== 'contact-details-form') return;
    event.preventDefault();
    void save();
  }
  function discard() {
    const dropped = !same(draft, base);
    draft = editable(base);
    message = ''; problem = null; asking = false;
    // Over a document, that page says it; Career profile would say it out of place.
    if (away) away(discardedWords(dropped, unconfirmedSave));
    else if (unconfirmedSave) options.onDiscard(dropped, true);
    else options.onDiscard(dropped);
  }

  function onClick(event: Event) {
    const target = event.target instanceof Element ? event.target.closest<HTMLButtonElement>('[data-contact-action]') : null;
    if (!target || !container?.contains(target)) return;
    const chosen = target.dataset.contactAction;
    if (chosen === 'back') (away ?? options.onBack)();
    else if (chosen === 'discard') {
      if (!unconfirmedSave || same(draft, base)) { discard(); return; }
      asking = true;
      render('keep');
      options.announce?.(maySaveStillStand);
    } else if (chosen === 'keep') {
      asking = false;
      render('discard');
    } else if (chosen === 'confirm-discard') discard();
    else if (chosen === 'retry') { render('heading'); void load(); }
    else if (chosen === 'replace' && elsewhere) {
      replaces = elsewhere.replaces; damaged = !elsewhere.details; elsewhere = null;
      render('save');
      void save();
    } else if (chosen === 'take-saved') {
      // The person chose to drop the typed words for the saved ones.
      draft = editable(base);
      render('heading');
      void load();
    }
  }

  return {
    unsaved,
    /** No answer told whether the last save took effect. */
    unconfirmed: () => unconfirmedSave,
    mount(element: HTMLElement, back?: (said?: string) => void) {
      container = element;
      away = back;
      element.addEventListener('input', onInput);
      element.addEventListener('submit', onSubmit);
      element.addEventListener('click', onClick);
      if (unsaved()) render('heading');
      else {
        read = 'loading';
        render('heading');
        void load();
      }
    },
    unmount() {
      if (!container) return;
      container.removeEventListener('input', onInput);
      container.removeEventListener('submit', onSubmit);
      container.removeEventListener('click', onClick);
      container = null;
    },
  };
}
