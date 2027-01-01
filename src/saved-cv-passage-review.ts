import type { TextComparison } from './saved-cv-receipt';

type Paragraphs = Extract<TextComparison, { state: 'matches' }>['paragraphs'];
type Options = {
  filename: string;
  version: string;
  language: string;
  paragraphs: Paragraphs;
  current(): boolean;
  onClose(): void;
};

const categories = [
  { title: 'Name', mark: 'Mark this passage as my name', absent: 'I can’t find my name' },
  { title: 'Contact details', mark: 'Mark this passage as contact details', absent: 'I can’t find my contact details' },
  { title: 'Essential text', mark: 'Mark this passage as essential text', absent: 'I can’t find my essential text' },
] as const;

let nextReview = 0;

export function mountSavedCvPassageReview(doc: Document, options: Options) {
  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  }

  const paragraphCount = options.paragraphs.length;
  const facts = new Map<string, number>();
  const passages = options.paragraphs.flatMap(({ style, text, source, equivalent }, index) => {
    // The name stands in the title style and is still one of the contact details.
    if (style !== 'body' && source.kind !== 'contact_details') return [];
    let label = 'Opportunity';
    let reference = '';
    if (source.kind === 'fact') {
      const key = source.id + '/' + source.revision;
      const number = facts.get(key) ?? facts.size + 1;
      facts.set(key, number);
      label = 'Profile fact ' + number;
      reference = 'Fact ' + source.id + ' · Revision ' + source.revision;
    } else if (source.kind === 'contact_details') {
      label = 'Your contact details';
    } else if (source.kind === 'narrative') {
      label = 'Selected narrative';
      reference = 'Version ' + source.fileVersionId + ' · SHA-256 ' + source.contentDigest;
    }
    return [{ number: index + 1, text, contact: source.kind === 'contact_details',
      origin: equivalent ? label + ' · Equivalent Unicode text' : label, reference }];
  });
  if (!passages.length) return null;

  const prefix = 'saved-cv-passage-' + ++nextReview;
  const panel = element('section');
  panel.dataset.savedCvPassageReview = '';
  const heading = element('h4', 'Check name and contact details');
  heading.id = prefix + '-heading';
  heading.tabIndex = -1;
  panel.setAttribute('aria-labelledby', heading.id);
  const identity = element('p', options.filename + ' · Version ' + options.version);
  const instructions = element('p', 'Find your name, contact details and essential wording in this saved file. Choices last only while this comparison is open. Page inspection is a separate step.');
  let at = 0, closed = false;
  const live = () => !closed && panel.isConnected && options.current();

  function button(text: string, run: () => void) {
    const control = element('button', text);
    control.type = 'button';
    control.className = 'button button-secondary';
    control.addEventListener('click', () => { if (live()) run(); });
    return control;
  }

  const navigation = element('div');
  navigation.dataset.passageNavigation = '';
  const previous = button('Previous paragraph', () => move(at - 1));
  const next = button('Next paragraph', () => move(at + 1));
  const jumpLabel = element('label', 'Jump to a paragraph');
  const jump = element('select');
  jump.id = prefix + '-paragraph';
  jumpLabel.htmlFor = jump.id;
  const entries = passages.map(passage => {
    const entry = element('option');
    entry.value = String(passage.number);
    return entry;
  });
  jump.append(...entries);
  jump.addEventListener('change', () => {
    if (live()) move(passages.findIndex(passage => String(passage.number) === jump.value));
    else jump.value = String(passages[at].number);
  });
  navigation.append(previous, next, jumpLabel, jump);

  const position = element('h5');
  const words = element('p');
  words.dataset.passageText = '';
  words.dir = 'auto';
  const origin = element('p');
  origin.dataset.passageSource = '';
  const reference = element('details');
  reference.dataset.passageReference = '';
  const referenceText = element('p');
  reference.append(element('summary', 'Source reference'), referenceText);

  const choices = element('fieldset');
  choices.dataset.passageChoices = '';
  choices.append(element('legend', 'What is in this passage?'));
  const missing = element('details');
  missing.dataset.passageMissing = '';
  missing.append(element('summary', 'I can’t find something'),
    element('p', 'The source beneath each paragraph identifies where its wording came from. To correct it, return to the comparison and open the current draft or saved material. Correct the source, review the wording and save another version. This saved file keeps its original wording.'));
  const summary = element('p');
  summary.dataset.passageSummary = '';
  summary.setAttribute('role', 'status');
  summary.setAttribute('aria-atomic', 'true');
  const back = button('Return to saved text', () => {
    dispose();
    options.onClose();
  });

  function checkbox(owner: HTMLElement, id: string, caption: string) {
    const input = element('input');
    input.type = 'checkbox';
    input.id = prefix + '-' + id;
    const label = element('label', caption);
    label.htmlFor = input.id;
    const row = element('div');
    row.append(input, label);
    owner.append(row);
    return input;
  }

  const roles = categories.map((category, index) => ({
    ...category,
    marked: new Set<number>(),
    missing: false,
    markControl: checkbox(choices, 'mark-' + index, category.mark),
    missingControl: checkbox(missing, 'missing-' + index, category.absent),
  }));
  for (const [index, role] of roles.entries()) {
    role.markControl.addEventListener('change', () => {
      const number = passages[at].number;
      if (live()) {
        if (role.markControl.checked) {
          if (index === 0) role.marked.clear();
          role.marked.add(number);
          role.missing = false;
        } else role.marked.delete(number);
      }
      updateChoices();
    });
    role.missingControl.addEventListener('change', () => {
      if (live() && !role.marked.size) role.missing = role.missingControl.checked;
      updateChoices();
    });
  }

  function updateChoices() {
    const number = passages[at].number;
    for (const role of roles) {
      role.markControl.checked = role.marked.has(number);
      role.missingControl.checked = role.missing;
      role.missingControl.disabled = role.marked.size > 0;
    }
    for (const [index, passage] of passages.entries()) {
      const marks = roles.filter(role => role.marked.has(passage.number)).map(role => role.title);
      const caption = ['Paragraph ' + passage.number, ...marks].join(' · ');
      if (entries[index].textContent !== caption) entries[index].textContent = caption;
    }
    const selections = roles.map(role => {
      const marked = [...role.marked].sort((a, b) => a - b);
      const result = marked.length ? (marked.length === 1 ? 'Paragraph ' : 'Paragraphs ') + marked.join(', ')
        : role.missing ? 'Could not find' : 'Not selected';
      return role.title + ': ' + result + '.';
    });
    const text = [position.textContent + '.', ...selections].join(' ');
    if (summary.textContent !== text) summary.textContent = text;
  }

  function move(index: number) {
    if (index >= 0 && index < passages.length && index !== at) {
      at = index;
      showPassage();
    } else jump.value = String(passages[at].number);
  }

  function showPassage() {
    const passage = passages[at];
    position.textContent = 'Paragraph ' + passage.number + ' of ' + paragraphCount;
    words.textContent = passage.text;
    // The person's contact details are not in the language of the document.
    if (passage.contact) words.removeAttribute('lang');
    else words.lang = options.language;
    origin.textContent = passage.origin;
    referenceText.textContent = passage.reference;
    reference.hidden = !passage.reference;
    previous.setAttribute('aria-disabled', String(at === 0));
    next.setAttribute('aria-disabled', String(at === passages.length - 1));
    jump.value = String(passage.number);
    updateChoices();
  }

  function dispose() { closed = true; }

  // Navigation stays ahead of the variable-height passage. Changing the
  // occurrence leaves the active control in place even for very long text.
  panel.append(heading, identity, instructions, navigation, position, words, origin, reference,
    choices, missing, summary, back);
  showPassage();
  return { panel, heading, dispose };
}
