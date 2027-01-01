/**
 * What the person reads about their name and contact details beside a CV or a
 * letter: what Kareero did not add to it, what has changed since, and when their
 * name stands in it twice.
 */
import type { ContactDetails, SavedContactDetails } from './contact-details';
import { sameContactDetails, type DocumentContactDetails } from './document-lines';

/** How a page of documents reaches the saved name and contact details. */
export type ContactAccess = {
  read(): Promise<SavedContactDetails | null>;
  /** Opens the page of details over this one and calls back on return. */
  open?: (returned: () => void) => void;
};

export const detailsUnreadableWords = 'Kareero could not read your contact details.';
export const preparationUnreadableWords = 'Kareero could not read your contact details, so nothing was prepared.';
export const preparationTooLongWords = 'This document is too long with your contact details, so nothing was prepared. Choose fewer or shorter facts or a shorter passage, or shorten your contact details in Career profile, then prepare it again.';
const addInProfile = 'You can add them in Career profile, under Name and contact details.';
const openInProfile = 'Open Career profile, then Name and contact details.';

/** The block which a document prepared from these saved details holds, and none when there is none. */
export function blockOf(details: ContactDetails): DocumentContactDetails | null {
  const { name, email, phone, place, lines } = details;
  const kept = lines.filter(Boolean);
  if (!name && !email && !phone && !place && !kept.length) return null;
  return { version: '1', ...name ? { name } : {}, ...email ? { email } : {}, ...phone ? { phone } : {},
    ...place ? { place } : {}, lines: kept };
}

export type NoticeDocument = {
  /** Names the document, so that another one reads the saved details again. */
  key: string;
  draft: { contactDetails?: DocumentContactDetails; paragraphs: { text: string }[] };
  /** Further text of the person which the document holds outside its paragraphs. */
  text?: string[];
  /** What to do when the saved details differ, where the page has no button for it. */
  remedy: string;
  /** `unfinished` is another change which the person has to save or undo first. */
  useNew?: { held(): boolean; unfinished(): boolean; run(block: DocumentContactDetails | null): void };
};

type Options = {
  /** A page without it says only what its document itself shows. */
  access?: ContactAccess;
  /** Names a control so that a page which redraws can focus it again. */
  mark(control: HTMLElement, name: string): void;
  active(): boolean;
};

export function createContactNotices(options: Options) {
  let saved: SavedContactDetails | null | undefined;
  let key: string | undefined;
  let ticket = 0;
  let current: { node: HTMLElement; shown: NoticeDocument } | undefined;

  function read() {
    const own = ++ticket;
    if (!options.access) return;
    void options.access.read().catch(() => null).then(value => {
      if (own !== ticket) return;
      saved = value;
      repaint();
    });
  }

  function button(doc: Document, label: string, name: string, action: () => void, held = false) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    control.dataset.contactNotice = name;
    options.mark(control, name);
    if (held) control.setAttribute('aria-disabled', 'true');
    control.addEventListener('click', () => {
      if (control.isConnected && options.active() && control.getAttribute('aria-disabled') !== 'true') action();
    });
    return control;
  }

  function openDetails() {
    options.access?.open?.(() => {
      if (!current || !options.active()) return;
      // Focus returns to these words at once; what they say follows the reading.
      (current.node.querySelector<HTMLElement>('button') ?? current.node).focus();
      read();
    });
  }

  function paint(node: HTMLElement, shown: NoticeDocument) {
    const doc = node.ownerDocument;
    const block = shown.draft.contactDetails;
    const rows: HTMLElement[] = [];
    const say = (words: string) => {
      const line = doc.createElement('p');
      line.className = 'supporting';
      line.textContent = words;
      rows.push(line);
    };
    if (!block) say('Kareero did not add your name or contact details to this document.');
    else {
      if (block.name === undefined) say('Kareero did not add your name to this document.');
      if (block.email === undefined && block.phone === undefined) say('Kareero did not add an email or phone to this document.');
    }
    const missing = rows.length > 0;
    const texts = [...shown.draft.paragraphs.map(paragraph => paragraph.text), ...shown.text ?? []];
    if (block?.name !== undefined && texts.some(text => text.split('\n').some(line => line.trim() === block.name))) {
      say('Your name is also in the text, so it appears twice.');
      say('Change the text if you want your name once.');
    }
    if (saved?.state === 'unreadable') {
      say(detailsUnreadableWords);
      if (options.access?.open) rows.push(button(doc, 'Open Career profile', 'contact-profile', openDetails));
      else say(openInProfile);
    } else {
      const now = saved ? saved.state === 'saved' ? blockOf(saved.details) : null : undefined;
      const changed = now !== undefined && !sameContactDetails(shown.draft, now ? { contactDetails: now } : {});
      if (changed) {
        say('Your contact details changed after this document was prepared.');
        const use = shown.useNew;
        if (use) {
          rows.push(button(doc, 'Use my new contact details', 'contact-use', () => {
            if (!use.held()) use.run(now);
          }, use.held()));
          if (use.unfinished()) say(shown.remedy);
        } else say(shown.remedy);
      }
      // Nothing is left to add when the saved details already hold what this document lacks.
      const complete = !!now && now.name !== undefined && (now.email !== undefined || now.phone !== undefined);
      if (missing && !complete) {
        if (options.access?.open) rows.push(button(doc, 'Add contact details', 'contact-add', openDetails));
        else say(addInProfile);
      }
    }
    const focused = node.contains(doc.activeElement);
    // Never leave the focus on words which say nothing.
    if (!rows.length && focused) say('This document holds your saved contact details.');
    node.replaceChildren(...rows);
    node.hidden = !rows.length;
  }

  function repaint() {
    if (!current || !options.active()) return;
    const { node, shown } = current;
    const doc = node.ownerDocument;
    const active = doc.activeElement;
    const owned = active instanceof HTMLElement && node.contains(active) ? active : null;
    paint(node, shown);
    if (!owned || owned === node || node.contains(owned)) return;
    const again = node.querySelector<HTMLElement>(`[data-contact-notice="${owned.dataset.contactNotice}"]`);
    (again ?? node.querySelector<HTMLElement>('button') ?? node).focus();
  }

  return {
    node(doc: Document, shown: NoticeDocument): HTMLElement {
      const node = doc.createElement('div');
      node.className = 'document-contact-notices';
      node.setAttribute('role', 'group');
      node.setAttribute('aria-label', 'Your contact details');
      node.tabIndex = -1;
      options.mark(node, 'contact-notices');
      current = { node, shown };
      if (key !== shown.key) {
        key = shown.key;
        saved = undefined;
        paint(node, shown);
        read();
      } else paint(node, shown);
      return node;
    },
    /** Reads the saved details again, after a request which found them changed. */
    refresh: read,
    dispose() { ticket++; current = undefined; },
  };
}
