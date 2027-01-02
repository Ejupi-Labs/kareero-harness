import type { CvDraftService, DraftView, FactReference } from './campaign-cv-draft';
import { validLayoutPreview, type CvLayout, type CvLayoutPreview } from './campaign-cv-layout';
import type { SavedDocument } from './career-documents';
import { contactCaption, equalColumnsWords, isLaterVersion, laterVersionWords, markContactLine, twoColumnLines, mostlyRightToLeft, type DocumentLine } from './document-lines';
import { focusWithoutMovingReadingPosition, focusWorkspaceControl } from './workspace-focus';
import { mountGraphicalFileDecision, type GraphicalFileReference } from './campaign-cv-graphical-action';
import { mountCvPhotoEditor, type CvPhotoState } from './campaign-cv-photo-editor';
import type { PhotoDecision } from './native-cv-photo';
import './campaign-cv-layout-editor.css';

type Options = {
  draft: DraftView;
  preview: NonNullable<CvDraftService['previewLayout']>;
  graphicalFile?: CvDraftService['graphicalFile'];
  originalFile?: SavedDocument | null;
  originalCurrent(): boolean;
  makeId?: () => string;
  onHistory?: (file: GraphicalFileReference) => void;
  active(): boolean;
  back(): void;
};
const widths = { equal: [4333, 4333], wider_left: [5070, 3596], wider_right: [3596, 5070] } as const;

type Line = Pick<DocumentLine, 'text' | 'provenance'>;

function fromSection(paragraph: Line, section: FactReference) {
  const source = paragraph.provenance;
  return source.kind === 'fact' && source.id === section.id && source.revision === section.revision;
}

// Keep paragraph occurrences in their original order. This estimate balances
// whole paragraphs, without claiming to measure Word's line or page breaks.
function columnStart(rows: Line[], layout: CvLayout) {
  const start = layout.startNext;
  if (start) return rows.findIndex(line => fromSection(line, start));
  if (rows.length < 2) return rows.length;
  const [left, right] = widths[layout.widths];
  const height = (line: Line, width: number) => 1 + Math.ceil(Array.from(line.text).length / (width / 120));
  let before = 0, after = rows.reduce((total, row) => total + height(row, right), 0);
  let split = 1, difference = Infinity;
  for (let i = 0; i + 1 < rows.length; i++) {
    before += height(rows[i], left);
    after -= height(rows[i], right);
    const gap = Math.abs(before - after);
    if (gap < difference) { difference = gap; split = i + 1; }
  }
  return split;
}

let nextVisit = 0;

export function mountCvLayoutComparison(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  const source = structuredClone(options.draft);
  const review = source.review.draft;
  const visit = 'cv-appearance-' + ++nextVisit;
  let generation = 0, pending = false, disposed = false;
  let releaseDecision: ReturnType<typeof mountGraphicalFileDecision> | undefined;
  let releasePhoto: (() => void) | undefined, photoBusy = false, filePending = false;
  // The removal which the page has described, until Undo or another change is asked for.
  let deleteRemoved: { generation: string; send(): void } | undefined;
  function retireDecision() {
    releaseDecision?.dispose();
    releaseDecision = undefined;
  }
  function retireLayout() {
    releasePhoto?.();
    releasePhoto = undefined;
    photoBusy = filePending = false;
    retireDecision();
  }
  function element<K extends keyof HTMLElementTagNameMap>(tag: K, value?: string, style?: string) {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    if (style) node.className = style;
    return node;
  }
  const panel = element('section', undefined, 'campaign-cv-comparison');
  const current = () => !disposed && panel.isConnected && panel.parentElement === host && options.active();
  function button(label: string, action: () => void, primary = false) {
    const control = element('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    control.type = 'button';
    control.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    });
    control.addEventListener('click', () => {
      if (current() && !control.closest('[hidden], [inert]') && control.getAttribute('aria-disabled') !== 'true') action();
    });
    return control;
  }
  const headline = element('header');
  const title = element('h2', 'Compare CV layouts');
  title.tabIndex = -1;
  title.id = visit + '-title';
  panel.setAttribute('aria-labelledby', title.id);
  headline.append(title, button('Back to CV', options.back));
  panel.append(headline, element('p', review.source.listingTitle + ' · Saved revision ' + source.head.ordinal, 'cv-layout-source'),
    element('p', 'Both layouts use the same saved words. Comparing them leaves your files and applications unchanged.', 'hint'));

  const appearance = element('fieldset', undefined, 'cv-appearance');
  appearance.append(element('legend', 'Appearance'));
  function choice(name: string, checked: boolean) {
    const radio = element('input');
    radio.type = 'radio';
    radio.name = visit;
    radio.value = name;
    radio.checked = checked;
    const label = element('label');
    label.append(radio, element('span', name));
    appearance.append(label);
    return radio;
  }
  const plain = choice('Plain', true), graphical = choice('Graphical', false);
  const parameters = element('div', undefined, 'cv-layout-parameters');
  function select(name: string, key: string, items: [string, string][]) {
    const group = element('div');
    const label = element('label', name);
    const control = element('select');
    label.htmlFor = control.id = visit + '-' + key;
    for (const [value, words] of items) {
      const option = element('option', words);
      option.value = value;
      control.append(option);
    }
    group.append(label, control);
    parameters.append(group);
    return control;
  }
  const width = select('Column widths', 'widths', source.equalColumnsOnly ? [['equal', 'Equal']] : [
    ['equal', 'Equal'], ['wider_left', 'Wider left'], ['wider_right', 'Wider right'],
  ]);
  const starts: [string, string][] = [['auto', 'Automatic flow']];
  for (let index = 1; index < source.head.order.length; index++) {
    const paragraph = review.paragraphs.find(line => fromSection(line, source.head.order[index]));
    if (!paragraph) continue;
    const words = Array.from(paragraph.text);
    const lead = words.slice(0, 62).join('') + (words.length > 62 ? '…' : '');
    starts.push([String(index), 'Start section ' + (index + 1) + ' in the next column · ' + lead]);
  }
  const placement = select('Section placement', 'placement', starts);
  const position = element('p', '', 'hint');
  position.id = visit + '-placement-note';
  placement.setAttribute('aria-describedby', position.id);
  placement.disabled = starts.length === 1;
  const generate = button('Preview layout', () => void preview(), true);
  const controls = element('div', undefined, 'cv-layout-tools');
  controls.append(parameters, position, generate);
  if (source.equalColumnsOnly) {
    const reason = element('p', equalColumnsWords, 'hint');
    reason.id = visit + '-widths-note';
    width.setAttribute('aria-describedby', reason.id);
    parameters.after(reason);
  }
  const status = element('p', '', 'cv-layout-status');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  const content = element('div', undefined, 'cv-layout-result');
  panel.append(appearance, controls, status, content);
  let selectedAppearance = plain.checked, selectedWidth = width.value, selectedPlacement = placement.value;

  const locked = () => photoBusy || filePending;
  function refreshControls() {
    // A native radio click changes the whole group before its click handler.
    plain.disabled = graphical.disabled = locked();
    if (pending || locked()) generate.setAttribute('aria-disabled', 'true');
    else generate.removeAttribute('aria-disabled');
    for (const control of [plain, graphical, width, placement]) {
      if (locked()) control.setAttribute('aria-disabled', 'true');
      else control.removeAttribute('aria-disabled');
    }
    releaseDecision?.setBlocked(photoBusy);
  }

  function paragraphs(parent: HTMLElement, lines: DocumentLine[], plainLayout = false) {
    for (const line of lines) {
      const entry = element('p', line.text);
      entry.dataset.layoutParagraph = '';
      markContactLine(entry, line);
      if (line.provenance.kind === 'contact_details' && line.style === 'body') entry.dataset.bodyLine = '';
      // The Plain file writes it as the smaller heading, the two-column file in bold.
      if (line.style === 'heading') entry.dataset[plainLayout ? 'headingLine' : 'jobTitleLine'] = '';
      parent.append(entry);
    }
  }
  function readingOrder(lines: DocumentLine[], signed: boolean) {
    const disclosure = element('details');
    const list = element('ol');
    for (const line of lines) {
      const item = element('li', line.text);
      markContactLine(item, line);
      list.append(item);
    }
    disclosure.append(element('summary', 'Reading order'), ...signed ? [contactCaption(doc)] : [], list);
    return disclosure;
  }
  function showDocument(data?: CvLayoutPreview) {
    const shown = data ?? review;
    const lines = twoColumnLines(shown), signed = !!shown.contactDetails;
    const sheet = element('div', undefined, 'cv-layout-sheet');
    const caption = signed ? [contactCaption(doc)] : [];
    if (!data) {
      paragraphs(sheet, lines, true);
      content.replaceChildren(element('h3', 'Plain · Single column'), ...caption, sheet);
      return;
    }
    const { layout } = data;
    const first = lines.findIndex(row => row.provenance.kind === 'fact');
    const head = first < 0 ? lines.length : first;
    // The file of a CV which stands on the right starts its columns there and
    // puts its header on that side. Only such a CV has equal columns alone.
    const fromRight = !!source.equalColumnsOnly;
    if (fromRight) sheet.dataset.fromRight = '';
    // Each line reads in its own direction, by the same rule as in the file.
    const ownDirection = (part: HTMLElement) => {
      for (const entry of part.querySelectorAll<HTMLElement>('[data-layout-paragraph]')) {
        entry.dir = mostlyRightToLeft(entry.textContent ?? '') ? 'rtl' : 'auto';
      }
    };
    paragraphs(sheet, lines.slice(0, head));
    if (fromRight) ownDirection(sheet);
    const drawing = element('p');
    drawing.hidden = true;
    sheet.append(drawing);
    const body = lines.slice(head);
    if (body.length) {
      const grouping = element('div', undefined, 'cv-layout-columns');
      const [left, right] = widths[layout.widths];
      grouping.style.setProperty('--first-column', left + 'fr');
      grouping.style.setProperty('--second-column', right + 'fr');
      const start = columnStart(body, layout);
      if (fromRight) grouping.dir = 'rtl';
      const column = (side: 'Left' | 'Right', rows: DocumentLine[]) => {
        const part = element('div', undefined, 'cv-layout-' + side.toLowerCase());
        part.append(element('h4', side + ' column', 'cv-layout-marker'));
        paragraphs(part, rows);
        if (fromRight) ownDirection(part);
        if (!rows.length) part.append(element('span', 'No text starts here in this estimate.', 'hint'));
        grouping.append(part);
      };
      column(fromRight ? 'Right' : 'Left', body.slice(0, start));
      column(fromRight ? 'Left' : 'Right', body.slice(start));
      sheet.append(grouping);
    }
    const facts = element('details');
    const byteCount = element('p'), digest = element('code');
    facts.append(element('summary', 'Generated file details · DOCX'), byteCount, element('strong', 'SHA-256'), digest);
    function fileDetails(effective?: CvLayoutPreview) {
      facts.hidden = !effective;
      byteCount.textContent = effective ? effective.byteLength.toLocaleString() + ' bytes · Editable Word document.' : '';
      digest.textContent = effective?.contentDigest ?? '';
    }
    function showPhoto(state: CvPhotoState | null) {
      drawing.replaceChildren();
      drawing.hidden = true;
      if (state?.outcome !== 'ready' || !state.photo || !state.previewPng) return;
      const photo = state.photo;
      const crop = photo.mode === 'crop' ? photo.crop : { x: 0, y: 0, side: 0 };
      const imageWidth = photo.mode === 'crop' ? crop.side : photo.width;
      const imageHeight = photo.mode === 'crop' ? crop.side : photo.height;
      const scale = 32 / Math.max(imageWidth, imageHeight);
      const ns = 'http://www.w3.org/2000/svg';
      const frame = doc.createElementNS(ns, 'svg');
      frame.setAttribute('viewBox', `${crop.x} ${crop.y} ${imageWidth} ${imageHeight}`);
      frame.setAttribute('overflow', 'hidden');
      frame.setAttribute('width', `${imageWidth * scale}mm`);
      frame.setAttribute('height', `${imageHeight * scale}mm`);
      frame.setAttribute('role', 'img');
      frame.setAttribute('aria-label', photo.mode === 'fit' ? 'Whole photo in the CV' : 'Cropped photo in the CV');
      const image = doc.createElementNS(ns, 'image');
      image.setAttribute('width', String(photo.width));
      image.setAttribute('height', String(photo.height));
      image.setAttribute('preserveAspectRatio', 'none');
      image.setAttribute('href', 'data:image/png;base64,' + state.previewPng);
      frame.append(image);
      drawing.append(frame);
      drawing.hidden = false;
    }
    const estimate = body.length
      ? 'Estimated columns. Word can wrap text and move it between pages differently.'
      : 'This revision has no fact sections. Its opening text uses the full width.';
    content.replaceChildren(element('h3', 'Graphical · Estimated layout'), element('p', estimate, 'hint'),
      ...caption, sheet, readingOrder(lines, signed), facts);
    const service = options.graphicalFile, makeId = options.makeId;
    if (!service || !makeId) { fileDetails(data); return; }
    if (!body.length) {
      fileDetails(data);
      content.prepend(element('p', 'Return to the CV and include a section before saving a two-column file.', 'hint'));
      return;
    }
    const request = generation;
    const area = element('section', undefined, 'cv-graphical-file');
    area.setAttribute('aria-label', 'Two-column Word document');
    content.prepend(area);
    const owns = () => current() && generation === request && graphical.checked && area.parentElement === content;
    const photoArea = element('div');
    function present(effective: CvLayoutPreview, photo?: PhotoDecision) {
      const hadFocus = area.contains(doc.activeElement);
      retireDecision();
      area.replaceChildren();
      releaseDecision = mountGraphicalFileDecision(area, {
        source, preview: effective, photo, service: service!, makeId: makeId!, onHistory: options.onHistory, active: owns,
        originalFile: options.originalFile, originalCurrent: options.originalCurrent,
        onFilePending(value) {
          if (!owns()) return;
          filePending = value;
          // Staging a photo already blocks file actions. While the file owns
          // this choice keep the photo readable and its controls unavailable.
          for (const control of photoArea.querySelectorAll('button')) {
            if (value) control.setAttribute('aria-disabled', 'true');
            else control.removeAttribute('aria-disabled');
          }
          refreshControls();
        },
      });
      releaseDecision.setBlocked(photoBusy);
      if (hadFocus && (!doc.activeElement || doc.activeElement === doc.body)) {
        const next = area.querySelector<HTMLButtonElement>('button:not([hidden])');
        if (next) focusWithoutMovingReadingPosition(next);
      }
    }
    if (!service.photo) {
      fileDetails(data);
      present(data);
      return;
    }
    fileDetails();
    content.prepend(photoArea);
    // The native editor instance has its own identity, separate from the
    // operation IDs for deliberate photo changes and document reviews.
    const editorId = doc.defaultView!.crypto.randomUUID();
    const photoService = service.photo(structuredClone(data), editorId);
    releasePhoto = mountCvPhotoEditor(photoArea, {
      service: photoService, makeId,
      onRemovalSaid(generation) {
        if (owns()) deleteRemoved = { generation, send: () => photoService.finish(generation) };
      },
      onRemovalWithdrawn() { deleteRemoved = undefined; },
      active: () => owns() && photoArea.parentElement === content,
      onBusy(busy) {
        if (!owns()) return;
        photoBusy = busy;
        refreshControls();
      },
      onChange(value) {
        if (!owns()) return;
        showPhoto(value);
        if (value?.outcome === 'ready') {
          const photo: PhotoDecision = value.generation === null ? 'off' : { generation: value.generation, choice: value.photo };
          const effective = { ...data, byteLength: value.byteLength, contentDigest: value.contentDigest };
          fileDetails(effective);
          present(effective, photo);
          status.textContent = 'Layout ready for revision ' + source.head.ordinal + '. The actual pages have not been inspected.';
        } else {
          retireDecision();
          area.replaceChildren();
          fileDetails();
        }
      },
    });
  }
  function progress(value: boolean) {
    pending = value;
    refreshControls();
  }
  function changed() {
    if (locked()) {
      plain.checked = selectedAppearance; graphical.checked = !selectedAppearance;
      width.value = selectedWidth; placement.value = selectedPlacement;
      return;
    }
    selectedAppearance = plain.checked; selectedWidth = width.value; selectedPlacement = placement.value;
    retireLayout();
    generation++;
    progress(false);
    controls.hidden = !graphical.checked;
    content.replaceChildren();
    if (plain.checked) {
      status.textContent = '';
      showDocument();
    } else {
      position.textContent = placement.disabled ? 'An explicit column start needs at least two sections.'
        : placement.value === 'auto' ? 'Let sections flow in their saved order.' : placement.selectedOptions[0].text;
      status.textContent = 'Preview the layout to compare this choice. No document will be saved.';
    }
  }
  async function preview() {
    if (pending || locked() || !graphical.checked || !current()) return;
    const selected = width.value;
    if (selected !== 'equal' && selected !== 'wider_left' && selected !== 'wider_right') return;
    const index = placement.value === 'auto' ? null : Number(placement.value);
    if (index !== null && (!Number.isInteger(index) || index < 1 || !source.head.order[index])) return;
    const layout: CvLayout = { profile: 'two_columns_v1', widths: selected,
      startNext: index === null ? null : structuredClone(source.head.order[index]) };
    retireLayout();
    const request = ++generation;
    progress(true);
    status.textContent = 'Checking the saved revision and preparing the DOCX…';
    content.replaceChildren();
    let later = false, equalOnly = false;
    try {
      const result = await options.preview(structuredClone(source), structuredClone(layout));
      if (!current() || request !== generation) return;
      if (result.ok && validLayoutPreview(result.value, source, layout)) {
        showDocument(result.value);
        status.textContent = 'Layout ready for revision ' + source.head.ordinal +
          (releaseDecision ? '. The actual pages have not been inspected.' : '. No file was saved or inspected.');
        return;
      }
      later = !result.ok && isLaterVersion(result.reason);
      equalOnly = !result.ok && result.reason === 'equal_columns_only';
    } catch { /* Do not display native error strings or paths. */ }
    finally { if (current() && request === generation) progress(false); }
    if (!current() || request !== generation) return;
    content.replaceChildren();
    status.textContent = later ? laterVersionWords
      : equalOnly ? equalColumnsWords
      : 'Could not verify this layout. Return to the CV and refresh the saved draft, or try again.';
  }
  for (const control of [plain, graphical, width, placement]) {
    control.addEventListener('change', () => { if (current()) changed(); });
    control.addEventListener('click', event => { if (locked()) event.preventDefault(); });
    control.addEventListener('keydown', event => {
      if (locked() && 'key' in event && event.key !== 'Tab' && event.key !== 'Escape') event.preventDefault();
    });
  }
  changed();
  host.append(panel);
  return {
    focus() { if (current()) focusWorkspaceControl(title, headline); },
    ownsFocus: () => panel.contains(doc.activeElement),
    // Leaving the page, unlike another appearance or layout, ends the Undo of a removal.
    dispose() {
      disposed = true;
      generation++;
      retireLayout();
      deleteRemoved?.send();
      deleteRemoved = undefined;
      panel.remove();
    },
  };
}
