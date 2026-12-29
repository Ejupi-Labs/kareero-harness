/** One saved review in Document review history: its open action and the readable facts beside it. */
export type HistoryChoiceWords = {
  binding: string; label: string; name: string; reference: string; reviewReference: string;
  title: string; filename: string; source: string; reason: string; order: string;
  /** What the person must know before using this document, such as that Kareero cannot send it. */
  notice?: string;
};

/** The short ending which labels a file version or review. A label once given is never
    reassigned, so an action keeps its name when later entries arrive. */
export function referenceCues() {
  const known = new Set<string>();
  const given = new Map<string, string>();
  return {
    note(value: string) { known.add(value); },
    label(kind: string, value: string) {
      known.add(value);
      let words = given.get(value);
      if (words === undefined) {
        const others = [...known].filter(other => other !== value);
        let length = 4;
        while (length < value.length && others.some(other => other.endsWith(value.slice(-length)))) length++;
        words = length < value.length ? `ending ${value.slice(-length)}` : value;
        given.set(value, words);
      }
      return `${kind} ${words}`;
    },
  };
}

const vacancySegments = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
/** A recognizable start of a long job title for the action. The full title stays beside it. */
export function shortJobTitle(title: string) {
  const characters = Array.from(vacancySegments.segment(title), part => part.segment);
  if (characters.length <= 30) return title;
  const fragment = characters.slice(0, 29).join('').trimEnd();
  const boundary = fragment.lastIndexOf(' ');
  return `${boundary > fragment.length / 2 ? fragment.slice(0, boundary) : fragment}…`;
}

const latest = new WeakMap<HTMLButtonElement, HistoryChoiceWords>();
const lineClasses = ['review-choice-title', 'review-choice-file', 'review-choice-source', 'review-choice-reason', 'review-choice-order', 'review-choice-notice'];

/** The control must already be in its own list item. Its name and current state change at once.
    A caller may hold the adjacent lines back while the person is reading or selecting them. */
export function paintHistoryChoice(control: HTMLButtonElement, words: HistoryChoiceWords,
  present: (paint: () => void) => void = paint => paint()) {
  const doc = control.ownerDocument, item = control.parentElement!;
  if (!control.nextElementSibling) {
    const identity = doc.createElement('div'); identity.className = 'review-choice-identity';
    identity.append(doc.createElement('p'), doc.createElement('p')); item.append(identity);
    for (const className of lineClasses) {
      const line = doc.createElement('p'); line.className = className; item.append(line);
    }
  }
  // Unchanged text keeps its node, and with it any selection the person made.
  const set = (node: Element, value: string) => { if (node.textContent !== value) node.textContent = value; };
  set(control, words.label);
  if (control.getAttribute('aria-label') !== words.name) control.setAttribute('aria-label', words.name);
  control.dataset.reviewBinding = words.binding;
  latest.set(control, words);
  present(() => {
    const current = latest.get(control)!;
    const [identity, ...lines] = Array.from(item.children).slice(1);
    set(identity.children[0], current.reference);
    set(identity.children[1], current.reviewReference);
    [current.title, current.filename && `Filename ${current.filename}`, current.source, current.reason, current.order, current.notice]
      .forEach((value, index) => set(lines[index], value || ''));
  });
}
