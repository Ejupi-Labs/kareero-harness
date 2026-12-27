import './vacancy-source-trial.css';
import { mountSavedSources } from './saved-vacancy-sources';
import maintenanceDefinition from '../specs/try-a-vacancy-source/examples/maintenance-definition.json?raw';
import maintenancePages from '../specs/try-a-vacancy-source/examples/community.json?raw';
import hotelPages from '../specs/try-a-vacancy-source/examples/generated.json?raw';
import { createNativeVacancySourceTrial, sourceFields, type SourceDiagnostic, type SourceInput, type SourceObservation, type SourceResult } from './native-vacancy-source-trial';
import type { Invoke } from './local-goals';
import { button } from './workspace-controls';
import { captureDocumentScroll } from './document-recovery-feedback';
import { focusWithoutMovingReadingPosition, focusWorkspaceControl, revealWorkspaceControl } from './workspace-focus';

const fieldLabels = { id: 'Opening ID', title: 'Title', employer: 'Employer', location: 'Location', status: 'Status' };
const targetLabels = { definition: 'source definition', name: 'source name', pages: 'sample pages' };
const editLabels = { definition: 'Edit source definition', name: 'Edit source name', pages: 'Edit sample pages' };
const plural = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

type SourcePreview = Extract<SourceResult, { state: 'preview' }>;
type OpeningDisplay = { section: HTMLElement; heading: HTMLHeadingElement; list: HTMLUListElement; evidence: string };
type CheckPress = { control: HTMLButtonElement; key: string };
type PreparedResult = { result: SourceResult | null; openings?: OpeningDisplay };

// An observation includes several evidence labels and can belong to a conflict.
// Keep that actual construction, rather than distinct opening count, bounded.
const observationsPerTurn = 4;

function openingEvidence({ counts, openings }: SourcePreview) {
  return JSON.stringify([
    counts.checkedPages, counts.openings, counts.repeats, counts.conflicts, counts.closed,
    openings.map(({ id, observations }) => [id, observations.map(({ title, employer, location, status, positions }) =>
      [title, employer, location, status, positions.map(({ page, item }) => [page, item])])]),
  ]);
}
function activationKey(event: KeyboardEvent) {
  if (event.key === ' ') return 'Space';
  if (event.key !== 'Enter') return undefined;
  return event.code || (event.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD ? 'NumpadEnter' : 'Enter');
}

function diagnosticText(problem: SourceDiagnostic, mapping?: Record<string, string>) {
  const field = problem.field;
  const mapped = field && mapping?.[field];
  const property = mapped ? `the ${mapped} field (${field})` : `the ${field ?? 'required'} field`;
  const position = problem.page === undefined ? '' : `Page ${problem.page}${problem.item === undefined ? '' : `, item ${problem.item}`}`;
  const messages: Record<SourceDiagnostic['reason'], string> = {
    invalid_json: `The ${targetLabels[problem.target]} must be valid JSON. Check the quotes, commas and brackets.`,
    duplicate_key: `${position || `The ${targetLabels[problem.target]}`} repeats a key. Keep each key once per object.`,
    definition_too_large: 'The source definition exceeds 4,096 UTF-8 bytes. Remove extra whitespace or use a shorter definition.',
    definition_shape: 'The source definition must be one JSON object. Use the example to check its structure.',
    definition_missing_field: `The source definition needs ${property}. Add it and check the sample again.`,
    definition_extra_field: `The source definition contains an extra ${field === 'fields' ? 'mapping' : 'key'}. Use only the keys shown in the example.`,
    definition_value: field === 'version' ? 'Set the version to a whole number from 1 to 65,535.' :
      `Give ${property} 1 to 80 characters without spaces at either end or control characters.`,
    unsupported_schema: 'Set schema to the number 1 and use a schema 1 source definition.',
    unsupported_capability: 'The capability must be preview_examples to read pasted examples.',
    mapping_shape: 'Set fields to a JSON object with mappings for id, title, employer, location and status.',
    mapping_value: `Set ${property} to a direct property name. Start with an ASCII letter and use up to 40 letters, digits or underscores.`,
    repeated_mapping: `Give ${property} a distinct property name. Each mapping must read a different field.`,
    source_name: 'Enter a source name of 1 to 80 characters without spaces at either end or control characters.',
    pages_too_large: 'The sample pages exceed 65,536 UTF-8 bytes. Paste a smaller sample.',
    pages_shape: 'Put the sample in a JSON object with a single pages array.',
    page_count: 'Include between one and eight sample pages.',
    page_shape: `${position} needs a state and an items array. Use just those two keys.`,
    page_state: `${position} needs a state of more, complete or unavailable.`,
    item_count: `${position} can contain up to 12 items. Shorten that page and check again.`,
    page_unavailable: `${position} is unavailable. Paste a replacement page.`,
    unavailable_items: `${position} is marked unavailable and must have an empty items array.`,
    terminal_tail: `${position} follows a complete or unavailable page. Remove the extra pages or correct the earlier state.`,
    more_pages: `${position} is missing. Add the page or set the last state to complete if the sample ends there.`,
    example_needed: 'Page 1 needs at least one item to create a mapping. Paste a first page with an opening.',
    item_shape: `${position} must be a JSON object with the five mapped text fields.`,
    item_missing_field: `${position} is missing ${property}. Add it and check again.`,
    item_extra_field: `${position} contains an extra field. Keep just the five mapped fields.`,
    item_value: field === 'status' ? `${position} needs an exact status of open or closed in ${property}.` :
      `${position} needs 1 to ${field === 'id' ? '80' : '200'} characters in ${property}, without spaces at either end or control characters.`,
    missing_alias: `${position} needs one recognized property for ${field}. Use the example names or supply an explicit definition.`,
    ambiguous_field: `${position} has multiple recognized properties for ${field}. Keep one or supply an explicit definition.`,
  };
  return messages[problem.reason];
}

/** Measure a textarea's active selection end using its current wrapping and typography. */
function revealOversizedEditingPoint(field: HTMLTextAreaElement, offset: number, previousScroll: number) {
  const doc = field.ownerDocument;
  const view = doc.defaultView!;
  const target = field.getBoundingClientRect();
  const viewport = view.visualViewport;
  const height = viewport?.height ?? view.innerHeight;
  if (target.height + 20 <= height || !field.clientWidth || !field.clientHeight) return;

  // Native textarea selections have no DOM Range. Measure an invisible copy of
  // the text in the actual content width, including any wrapping and padding.
  const style = view.getComputedStyle(field);
  const mirror = doc.createElement('div');
  mirror.setAttribute('aria-hidden', 'true');
  mirror.style.cssText = `position: fixed; top: 0; left: 0; visibility: hidden; pointer-events: none;
    box-sizing: border-box; width: ${field.clientWidth}px; white-space: pre-wrap;`;
  for (const property of ['font-family', 'font-size', 'font-weight', 'font-style', 'font-stretch',
    'font-variant', 'line-height', 'letter-spacing', 'word-spacing', 'tab-size', 'text-indent',
    'text-align', 'direction', 'unicode-bidi', 'overflow-wrap', 'word-break', 'padding']) {
    mirror.style.setProperty(property, style.getPropertyValue(property));
  }
  const text = doc.createTextNode(field.value + '\u200b');
  mirror.append(text);
  doc.body.append(mirror);
  const range = doc.createRange();
  range.setStart(text, offset);
  range.collapse(true);
  const caret = range.getBoundingClientRect();
  mirror.remove();
  if (caret.height <= 0) return;

  // Restore the prior internal reading position where possible, then allow for
  // text that wrapped differently while the editor was unfocused.
  field.scrollTop = previousScroll;
  if (caret.top < field.scrollTop) field.scrollTop = Math.floor(caret.top);
  else if (caret.bottom > field.scrollTop + field.clientHeight) {
    field.scrollTop = Math.ceil(caret.bottom - field.clientHeight);
  }
  const top = target.top + field.clientTop + caret.top - field.scrollTop;
  const bottom = top + caret.height;
  const min = viewport?.offsetTop ?? 0;
  const max = min + height;
  const clearance = 10;
  const distance = top < min + clearance ? Math.floor(top - min - clearance)
    : bottom > max - clearance ? Math.ceil(bottom - max + clearance) : 0;
  if (distance) view.scrollTo({ top: view.scrollY + distance, behavior: 'instant' });
}

export function mountVacancySourceTrial(host: HTMLElement, options: {
  back: () => void;
  call?: Invoke;
}) {
  const doc = host.ownerDocument;
  const view = doc.defaultView!;
  const preview = createNativeVacancySourceTrial(options.call);
  const section = doc.createElement('section');
  section.className = 'detail vacancy-source-trial';
  section.dataset.mode = 'supplied';
  section.innerHTML = `
    <h1 tabindex="-1" data-focus="vacancy-sources-heading">Vacancy sources</h1>
    <p class="intro">Check how a source reads sample vacancies. Checking alone saves nothing and connects to no service.</p>
    <fieldset class="source-trial-modes">
      <legend>How would you like to try a source?</legend>
      <label><input type="radio" name="vacancy-source-mode" value="supplied" checked> Check a definition</label>
      <label><input type="radio" name="vacancy-source-mode" value="create"> Create from a sample</label>
    </fieldset>
    <div class="source-trial-fields">
      <div class="field" data-source-field="definition">
        <label for="vacancy-source-definition">Source definition</label>
        <p class="hint" id="vacancy-source-definition-hint">Paste a contributor’s JSON definition (schema 1).</p>
        <textarea id="vacancy-source-definition" aria-describedby="vacancy-source-definition-hint" spellcheck="false" autocapitalize="off" autocomplete="off"></textarea>
      </div>
      <div class="field" data-source-field="name" hidden>
        <label for="vacancy-source-name">Source name</label>
        <p class="hint" id="vacancy-source-name-hint">Use a short name so you can recognize the proposed definition.</p>
        <input id="vacancy-source-name" type="text" aria-describedby="vacancy-source-name-hint" autocomplete="off" spellcheck="false">
      </div>
      <div class="field" data-source-field="pages">
        <label for="vacancy-source-pages">Sample pages</label>
        <p class="hint" id="vacancy-source-pages-hint">Paste a JSON object with one to eight pages, in order.</p>
        <textarea id="vacancy-source-pages" aria-describedby="vacancy-source-pages-hint" spellcheck="false" autocapitalize="off" autocomplete="off"></textarea>
      </div>
    </div>
    <div class="actions source-trial-actions">
      ${button('Check sample', 'check-vacancy-source')}
      ${button('Use an example', 'fill-vacancy-source-example', { secondary: true })}
      ${button('Back to Settings', 'back-vacancy-source', { secondary: true })}
      <p class="supporting source-trial-progress" hidden>Checking sample…</p>
    </div>
    <div class="source-trial-result"></div>`;
  host.replaceChildren(section);
  const definition = section.querySelector<HTMLTextAreaElement>('#vacancy-source-definition')!;
  const name = section.querySelector<HTMLInputElement>('#vacancy-source-name')!;
  const pages = section.querySelector<HTMLTextAreaElement>('#vacancy-source-pages')!;
  const fields = { definition, name, pages };
  const output = section.querySelector<HTMLElement>('.source-trial-result')!;
  const check = section.querySelector<HTMLButtonElement>('[data-action="check-vacancy-source"]')!;
  const example = section.querySelector<HTMLButtonElement>('[data-action="fill-vacancy-source-example"]')!;
  const back = section.querySelector<HTMLButtonElement>('[data-action="back-vacancy-source"]')!;
  const progress = section.querySelector<HTMLElement>('.source-trial-progress')!;
  const lifecycle = new AbortController();
  const listeners = { signal: lifecycle.signal };
  let tabbing = false;
  let mode: SourceInput['mode'] = 'supplied';
  let pressed: CheckPress | undefined;
  let pending: { controller: AbortController; timeout: number; progressFrame?: number; release: (press: CheckPress) => void } | undefined;
  let problemField: keyof typeof fields | undefined;
  let openingDisplay: OpeningDisplay | undefined;

  function sourceInput(): SourceInput {
    return mode === 'supplied' ? { mode, definition: definition.value, pages: pages.value }
      : { mode, name: name.value, pages: pages.value };
  }

  const saved = mountSavedSources(section, {
    draft: () => JSON.stringify([mode, definition.value, name.value, pages.value]),
    hasWork: () => Boolean(definition.value || name.value || pages.value || pending || output.childElementCount),
    use(source) {
      mode = 'supplied';
      section.dataset.mode = mode;
      section.querySelector<HTMLInputElement>('input[name="vacancy-source-mode"][value="supplied"]')!.checked = true;
      definition.parentElement!.hidden = false;
      name.parentElement!.hidden = true;
      name.value = '';
      definition.value = JSON.stringify(source, null, 2);
      pages.value = '';
      resumeEditing.delete(definition);
      resumeEditing.delete(pages);
      invalidate();
      focusWorkspaceControl(pages, pages.parentElement);
    },
  }, lifecycle.signal, options.call);

  function updateExample() {
    example.hidden = pages.value !== '' || (mode === 'supplied' ? definition.value !== '' : name.value !== '');
  }
  function clearResult(keepPrevious = false) {
    saved.changed();
    if (keepPrevious && openingDisplay) {
      for (const child of Array.from(output.children)) {
        if (child !== openingDisplay.section) child.remove();
      }
      openingDisplay.heading.textContent = 'Previous sample openings';
    } else {
      output.replaceChildren();
      openingDisplay = undefined;
    }
    if (!problemField) return;
    const input = fields[problemField];
    input.removeAttribute('aria-invalid');
    input.setAttribute('aria-describedby', `${input.id}-hint`);
    problemField = undefined;
  }
  function clearPending() {
    if (!pending) return;
    view.clearTimeout(pending.timeout);
    if (pending.progressFrame !== undefined) view.cancelAnimationFrame(pending.progressFrame);
    pending.controller.abort();
    pending = undefined;
    check.removeAttribute('aria-disabled');
    progress.hidden = true;
  }
  function invalidate() {
    clearPending();
    clearResult();
    updateExample();
  }
  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, className?: string) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  }
  function facts(values: [string, string][], className: string) {
    const list = element('dl', undefined, className);
    for (const [label, value] of values) {
      const pair = element('div');
      pair.append(element('dt', label), element('dd', value));
      list.append(pair);
    }
    return list;
  }
  function observation(entry: SourceObservation, showTitle: boolean) {
    const row = element('div', undefined, 'source-trial-observation');
    if (showTitle) row.append(element('p', entry.title, 'source-trial-observation-title'));
    // Keep an observation in one reading unit when a long list first appears.
    // The line breaks belong to the copied text as well as the layout.
    const evidence = element('p', undefined, 'source-trial-evidence');
    for (const [label, value] of [
      ['Employer', entry.employer],
      ['Location', entry.location],
      ['Status', entry.status === 'closed' ? 'Closed' : 'Open'],
      ['Evidence', entry.positions.map(({ page, item }) => `Page ${page}, item ${item}`).join(' · ')],
    ]) {
      const field = element('span', value);
      field.dir = 'auto';
      evidence.append((evidence.hasChildNodes() ? '\n' : '') + label + '\n', field);
    }
    row.append(evidence);
    return row;
  }
  function definitionDetails(result: SourcePreview) {
    const source = result.definition;
    if (!source) return;
    const metadata = element('section', undefined, 'source-trial-definition');
    const attribution = result.mode === 'create' ? 'Created by Kareero for this trial' : 'Unverified publisher claim';
    metadata.append(element('h2', 'Source definition'), facts([
      ['Source', source.name], ['Platform', source.platform], ['Publisher', source.publisher], ['Attribution', attribution],
      ['Version', String(source.version)], ['Access', 'Pasted examples only'],
    ], 'source-trial-facts'));
    metadata.append(element('h3', 'Field mapping'), facts(sourceFields.map(field => [fieldLabels[field], source.fields[field]]), 'source-trial-facts source-trial-mapping'));
    if (result.generatedDefinition !== undefined) {
      const label = element('label', 'Reusable definition');
      label.htmlFor = 'vacancy-source-proposal';
      const hint = element('p', 'You can also copy this JSON into Check a definition for another trial.', 'hint');
      hint.id = 'vacancy-source-proposal-hint';
      const proposal = element('textarea');
      proposal.id = 'vacancy-source-proposal';
      proposal.readOnly = true;
      proposal.spellcheck = false;
      proposal.setAttribute('aria-describedby', hint.id);
      proposal.value = result.generatedDefinition;
      metadata.append(label, hint, proposal);
    }
    return metadata;
  }
  function* openingDetails(result: SourcePreview, evidence: string): Generator<void, OpeningDisplay> {
    const section = element('section', undefined, 'source-trial-openings');
    const heading = element('h2', 'Sample openings');
    heading.id = 'vacancy-source-openings-heading';
    const list = element('ul', undefined, 'source-trial-opening-list');
    list.setAttribute('role', 'list');
    list.setAttribute('aria-labelledby', heading.id);
    let constructed = 0;
    for (const opening of result.openings) {
      const item = element('li');
      const identity = element('p', 'Opening ID ', 'source-trial-opening-id');
      identity.append(element('bdi', opening.id));
      item.append(element('h3', opening.observations[0].title), identity);
      if (opening.observations.length > 1) item.append(element('p', 'Check differences', 'source-trial-conflict'));
      for (const [index, entry] of opening.observations.entries()) {
        if (constructed === observationsPerTurn) {
          yield;
          constructed = 0;
        }
        item.append(observation(entry, index > 0));
        constructed++;
      }
      list.append(item);
    }
    const { repeats, conflicts, closed } = result.counts;
    section.append(heading, element('p',
      `${plural(repeats, 'repeat')} · ${plural(conflicts, 'conflicting opening')} · ${plural(closed, 'confirmed closure')}`, 'hint'), list);
    return { section, heading, list, evidence };
  }
  function listReadingTop(list: HTMLUListElement, preserveVisible = false) {
    if (doc.hidden || !doc.hasFocus()) return;
    const { top, bottom } = list.getBoundingClientRect();
    const viewport = view.visualViewport;
    const viewportTop = viewport?.offsetTop ?? 0;
    if (bottom <= viewportTop || top >= viewportTop + (viewport?.height ?? view.innerHeight)) return;
    const selection = doc.getSelection();
    if (preserveVisible || top < viewportTop || (selection?.isCollapsed === false && list.contains(selection.anchorNode))) return top;
  }
  function showDetails(fresh: DocumentFragment, result: SourcePreview | undefined, prepared: OpeningDisplay | undefined, input: SourceInput, readingTop?: number) {
    if (result) {
      const metadata = definitionDetails(result);
      if (metadata) {
        if (result.coverage === 'complete' && result.definition && !result.diagnostic && result.openings.length > 0 &&
            result.counts.openings === result.openings.length && JSON.stringify(sourceInput()) === JSON.stringify(input)) {
          saved.offerSave(metadata, input, result.definition);
        }
        fresh.append(metadata);
      }
    }
    if (openingDisplay && openingDisplay === prepared) {
      const { section, heading, list } = openingDisplay;
      heading.textContent = 'Sample openings';
      output.insertBefore(fresh, section);
      // Keep the same line in view if the new material above it moves these rows.
      if (readingTop !== undefined) {
        const distance = list.getBoundingClientRect().top - readingTop;
        if (distance) view.scrollTo({ top: view.scrollY + distance, behavior: 'instant' });
      }
      return;
    }
    openingDisplay = prepared;
    if (openingDisplay) fresh.append(openingDisplay.section);
    output.replaceChildren(fresh);
  }
  function resultAction(label: string, key: string, action: (event: MouseEvent) => void) {
    const control = element('button', label, 'button button-secondary');
    control.type = 'button';
    control.dataset.action = key;
    control.onclick = action;
    return control;
  }
  function focusOutcome(summary: HTMLElement) {
    const bounds = summary.getBoundingClientRect();
    const viewport = view.visualViewport;
    const clearance = 10;
    if (bounds.height + clearance * 2 <= (viewport?.height ?? view.innerHeight)) {
      focusWorkspaceControl(summary, output.querySelector<HTMLElement>('button, textarea'));
      return;
    }
    summary.focus({ preventScroll: true });
    if (doc.activeElement === summary) {
      view.scrollTo({ top: view.scrollY + bounds.top - (viewport?.offsetTop ?? 0) - clearance, behavior: 'instant' });
    }
  }
  function showResult({ result, openings }: PreparedResult, ownsReading: boolean, input: SourceInput, readingTop?: number) {
    const problem = result?.diagnostic;
    let text = 'Kareero could not check the sample. Try again.';
    if (result?.state === 'invalid') text = `Sample could not be checked. ${diagnosticText(result.diagnostic)}`;
    if (result?.state === 'preview') {
      const coverage = { complete: 'Sample complete.', partial: 'Partial sample.', unavailable: 'Sample unavailable.' };
      const counts = `${plural(result.counts.openings, 'opening')} across ${plural(result.counts.checkedPages, 'checked page')}.`;
      const next = problem ? diagnosticText(problem, result.definition?.fields) : result.generatedDefinition ?
        'Copy the reusable definition.' : 'Edit sample pages to compare again.';
      text = `${coverage[result.coverage]} ${counts} ${next}`;
    }
    const summary = element('h2', text, 'source-trial-outcome');
    summary.dataset.vacancySourceOutcome = '';
    summary.id = 'vacancy-source-outcome';
    summary.tabIndex = -1;
    const fresh = doc.createDocumentFragment();
    fresh.append(summary);
    if (problem) {
      problemField = problem.target;
      const field = fields[problem.target];
      field.setAttribute('aria-invalid', 'true');
      field.setAttribute('aria-describedby', `${field.id}-hint ${summary.id}`);
      fresh.append(resultAction(editLabels[problem.target], 'correct-vacancy-source', () => focusWorkspaceControl(field, field.parentElement)));
    } else if (!result) {
      fresh.append(resultAction('Try again', 'retry-vacancy-source', event => {
        focusWithoutMovingReadingPosition(check);
        start(clickPress(event));
      }));
    } else if (result.mode === 'supplied') {
      fresh.append(resultAction(editLabels.pages, 'edit-vacancy-source-pages', () => focusWorkspaceControl(pages, pages.parentElement)));
    }
    showDetails(fresh, result?.state === 'preview' ? result : undefined, openings, input, readingTop);
    if (ownsReading) focusOutcome(summary);
  }
  function clickPress(event: MouseEvent) {
    return event.detail === 0 && pressed?.control === event.currentTarget ? pressed : undefined;
  }
  function start(press?: CheckPress) {
    if (pending || lifecycle.signal.aborted || !section.isConnected) return;
    const input = sourceInput();
    clearResult(true);
    check.setAttribute('aria-disabled', 'true');
    // Lay out the shorter page before recording the reader's scroll position.
    // The browser can queue a notification for this change after the trial starts.
    check.getBoundingClientRect();
    let documentScroll = captureDocumentScroll(doc);
    const editors = [definition, pages].map(field => ({ field, left: field.scrollLeft, top: field.scrollTop }));
    const scrollUnchanged = () => documentScroll.unchanged() &&
      editors.every(({ field, left, top }) => field.scrollLeft === left && field.scrollTop === top);
    const controller = new AbortController();
    const signal = { signal: controller.signal, capture: true };
    const selectionIsClear = () => doc.getSelection()?.isCollapsed !== false;
    const actionFocused = () => doc.activeElement === check && !doc.hidden && doc.hasFocus();
    let reading = actionFocused() && selectionIsClear();
    let waitingForRelease = !!press;
    let received = false;
    let reply: PreparedResult | undefined;
    let preparationTimer: number | undefined;
    let drag: { kind: 'pointer'; pointerId: number } | { kind: 'mouse' } | undefined;
    let dragFrame: number | undefined;
    let progressDeferred = false;
    let readPreviousList = false;

    function gestureActive() { return drag !== undefined || dragFrame !== undefined; }
    function publish() {
      if (!reply || pending?.controller !== controller || gestureActive()) return;
      const owns = reading && actionFocused() && selectionIsClear() && scrollUnchanged();
      if (owns && waitingForRelease) return;
      const readingTop = !owns && openingDisplay ? listReadingTop(openingDisplay.list, readPreviousList) : undefined;
      clearPending();
      showResult(reply, owns, input, readingTop);
    }
    function releaseReading() {
      reading = false;
      publish();
    }
    function observeScroll() {
      if (!scrollUnchanged()) releaseReading();
    }
    function cancelDragFrame() {
      if (dragFrame !== undefined) view.cancelAnimationFrame(dragFrame);
      dragFrame = undefined;
    }
    function resumePresentation() {
      if (pending?.controller !== controller || gestureActive()) return;
      if (reply) publish();
      else if (progressDeferred) paintProgress();
    }
    function endDrag(immediate = false) {
      if (!gestureActive()) return;
      drag = undefined;
      if (immediate) {
        cancelDragFrame();
        resumePresentation();
      } else if (dragFrame === undefined) {
        // Let the browser finish the native pointer selection before adding
        // fresh summary and mapping content above its existing range.
        dragFrame = view.requestAnimationFrame(() => {
          dragFrame = undefined;
          resumePresentation();
        });
      }
    }
    function inPreviousList(target: EventTarget | null) {
      return !!openingDisplay && target instanceof Node && openingDisplay.list.contains(target);
    }
    function beginDrag(owner: NonNullable<typeof drag>) {
      cancelDragFrame();
      readPreviousList = true;
      drag = owner;
    }
    function pointerDown(event: PointerEvent) {
      if (event.button === 0 && event.isPrimary !== false && drag?.kind !== 'mouse') {
        if (inPreviousList(event.target)) {
          if (!drag) beginDrag({ kind: 'pointer', pointerId: event.pointerId });
        } else if (drag) {
          endDrag();
        }
      }
      if (event.target !== check) releaseReading();
    }
    function pointerEnded(event: PointerEvent) {
      if (drag?.kind === 'pointer' && drag.pointerId === event.pointerId) endDrag();
    }
    function observePrimaryRelease(event: PointerEvent) {
      if (drag?.kind === 'pointer' && drag.pointerId === event.pointerId && (event.buttons & 1) === 0) endDrag();
    }
    function mouseDown(event: MouseEvent) {
      // Pointer-capable browsers send this compatibility event as well.
      // Keep that gesture's identity and matching release rules intact.
      if (drag?.kind === 'pointer') return;
      if (event.button === 0 && (event.buttons & 1) !== 0) {
        if (inPreviousList(event.target)) {
          if (!drag && openingDisplay && listReadingTop(openingDisplay.list, true) !== undefined) {
            beginDrag({ kind: 'mouse' });
          }
        } else if (drag) {
          endDrag();
        }
      }
      if (event.target !== check) releaseReading();
    }
    function mouseEnded(event: MouseEvent) {
      if (drag?.kind === 'mouse' && event.button === 0) endDrag();
    }
    function observeMouseRelease(event: MouseEvent) {
      if (drag?.kind === 'mouse' && (event.buttons & 1) === 0) endDrag();
    }
    function interruptReading() {
      reading = false;
      endDrag(true);
      publish();
    }
    controller.signal.addEventListener('abort', () => {
      drag = undefined;
      cancelDragFrame();
      if (preparationTimer !== undefined) view.clearTimeout(preparationTimer);
      preparationTimer = undefined;
    });

    doc.addEventListener('focusin', releaseReading, signal);
    doc.addEventListener('pointerdown', pointerDown, signal);
    doc.addEventListener('mousedown', mouseDown, signal);
    view.addEventListener('mouseup', mouseEnded, signal);
    // A native release outside the document need not deliver mouseup.
    // The next mouse boundary also reports whether the primary remains held.
    for (const event of ['mousemove', 'mouseout', 'mouseleave', 'mouseover', 'mouseenter'] as const) {
      view.addEventListener(event, observeMouseRelease, { ...signal, passive: true });
    }
    view.addEventListener('pointerup', pointerEnded, signal);
    view.addEventListener('pointercancel', pointerEnded, signal);
    view.addEventListener('lostpointercapture', pointerEnded, signal);
    for (const event of ['pointermove', 'pointerout', 'pointerleave', 'pointerover', 'pointerenter'] as const) {
      view.addEventListener(event, observePrimaryRelease, { ...signal, passive: true });
    }
    doc.addEventListener('keydown', event => {
      if (event.target !== check || !activationKey(event)) releaseReading();
    }, signal);
    doc.addEventListener('selectionchange', () => { if (!selectionIsClear()) releaseReading(); }, signal);
    doc.addEventListener('copy', releaseReading, signal);
    doc.addEventListener('visibilitychange', interruptReading, signal);
    view.addEventListener('scroll', observeScroll, { ...signal, passive: true });
    view.addEventListener('wheel', releaseReading, { ...signal, passive: true });
    view.addEventListener('touchmove', releaseReading, { ...signal, passive: true });
    view.addEventListener('blur', interruptReading, { signal: controller.signal });
    function receive(result: SourceResult | null) {
      if (received || pending?.controller !== controller) return;
      received = true;
      // The command has returned. Local preparation must not use its deadline.
      view.clearTimeout(pending.timeout);
      function complete(prepared: PreparedResult) {
        if (pending?.controller !== controller) return;
        reply = prepared;
        publish();
      }
      if (result?.state !== 'preview' || !result.openings.length) { complete({ result }); return; }
      try {
        const evidence = openingEvidence(result);
        if (openingDisplay?.evidence === evidence) {
          complete({ result, openings: openingDisplay });
          return;
        }
        const preparation = openingDetails(result, evidence);
        function prepareTurn() {
          preparationTimer = undefined;
          if (pending?.controller !== controller) return;
          try {
            const step = preparation.next();
            if (step.done) complete({ result, openings: step.value });
            else {
              // A task, not a microtask or a paint-dependent frame, gives the
              // desktop input and backgrounded windows a chance to progress.
              preparationTimer = view.setTimeout(prepareTurn, 0);
            }
          } catch { complete({ result: null }); }
        }
        prepareTurn();
      } catch { complete({ result: null }); }
    }
    pending = {
      controller, timeout: view.setTimeout(() => receive(null), 10_000),
      release(released) {
        if (released !== press) return;
        waitingForRelease = false;
        publish();
      },
    };
    // A reply ready before the pending frame needs only its outcome. Expose
    // progress for work that spans a frame or for an outstanding key release.
    function paintProgress() {
      if (pending?.controller !== controller) return;
      pending.progressFrame = undefined;
      if (gestureActive()) { progressDeferred = true; return; }
      progressDeferred = false;
      const owns = reading && actionFocused() && selectionIsClear() && scrollUnchanged();
      const readingTop = !owns && openingDisplay ? listReadingTop(openingDisplay.list, readPreviousList) : undefined;
      progress.hidden = false;
      if (owns) {
        // Wrapped actions can put the pending line below the focused button.
        // Remember our scroll before its notification reaches the reader guard.
        revealWorkspaceControl(check, progress);
        documentScroll = captureDocumentScroll(doc);
      }
      if (readingTop !== undefined && openingDisplay) {
        const distance = openingDisplay.list.getBoundingClientRect().top - readingTop;
        if (distance) view.scrollTo({ top: view.scrollY + distance, behavior: 'instant' });
      }
    }
    pending.progressFrame = view.requestAnimationFrame(paintProgress);
    void preview(input).then(receive);
  }
  // WebKit can reveal only the first line of a textarea on Tab. Adjust the
  // page once on arrival, leaving caret placement and later scrolling alone.
  // WebKitGTK reports Shift+Tab with the physical Tab code and an
  // unidentified key. Keep the same arrival rules in both directions.
  const isTab = (event: KeyboardEvent) => event.key === 'Tab' ||
    (event.shiftKey && event.code === 'Tab' && event.key === 'Unidentified');
  // WebKit can reset a textarea to its first character twice during a
  // keyboard arrival, including once after focusin. Resume on the next
  // frame only if the same editor is still waiting at its previous position
  // or at that reset position.
  const resumeEditing = new WeakMap<HTMLTextAreaElement, () => void>();
  let arrival: number | undefined;
  function cancelArrival() {
    if (arrival !== undefined) view.cancelAnimationFrame(arrival);
    arrival = undefined;
  }
  lifecycle.signal.addEventListener('abort', cancelArrival, { once: true });
  for (const event of ['pointerdown', 'wheel', 'touchstart', 'keydown', 'input', 'visibilitychange']) {
    doc.addEventListener(event, cancelArrival, { ...listeners, capture: true, passive: true });
  }
  view.addEventListener('blur', cancelArrival, listeners);
  section.addEventListener('focusout', ({ target }) => {
    cancelArrival();
    if (!tabbing || !(target instanceof HTMLTextAreaElement)) return;
    const { value, selectionStart, selectionEnd, selectionDirection, scrollTop } = target;
    resumeEditing.set(target, () => {
      arrival = undefined;
      if (doc.hidden || doc.activeElement !== target || target.value !== value) return;
      const reset = target.selectionStart === 0 && target.selectionEnd === 0;
      const unchanged = target.selectionStart === selectionStart && target.selectionEnd === selectionEnd &&
        target.selectionDirection === selectionDirection;
      if (!reset && !unchanged) return;
      if (reset && selectionEnd !== 0) target.setSelectionRange(selectionStart, selectionEnd, selectionDirection);
      revealOversizedEditingPoint(target, selectionDirection === 'backward' ? selectionStart : selectionEnd, scrollTop);
    });
  }, listeners);
  doc.addEventListener('keydown', event => {
    tabbing = isTab(event) && !event.defaultPrevented && !event.altKey && !event.ctrlKey && !event.metaKey;
  }, listeners);
  doc.addEventListener('pointerdown', () => { tabbing = false; }, listeners);
  doc.addEventListener('focusin', event => {
    const field = event.target;
    if (field instanceof HTMLTextAreaElement) {
      const restore = resumeEditing.get(field);
      resumeEditing.delete(field);
      if (restore && tabbing) arrival = view.requestAnimationFrame(restore);
    }
    if (!tabbing) return;
    tabbing = false;
    if (!(field instanceof HTMLTextAreaElement || field instanceof HTMLInputElement && field === name) ||
        !section.contains(field)) return;
    if (field.getBoundingClientRect().height + 20 <= (view.visualViewport?.height ?? view.innerHeight)) {
      revealWorkspaceControl(field, field.closest<HTMLElement>('.field') ?? field.labels?.item(0));
    }
  }, listeners);
  section.addEventListener('input', event => {
    if (event.target instanceof HTMLTextAreaElement) resumeEditing.delete(event.target);
    if (Object.values(fields).some(field => field === event.target)) invalidate();
  }, listeners);
  section.addEventListener('change', event => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement) || target.name !== 'vacancy-source-mode' || !target.checked) return;
    mode = target.value === 'create' ? 'create' : 'supplied';
    section.dataset.mode = mode;
    definition.parentElement!.hidden = mode !== 'supplied';
    name.parentElement!.hidden = mode !== 'create';
    invalidate();
  }, listeners);
  section.addEventListener('keydown', event => {
    const key = activationKey(event);
    const control = event.target;
    if (!key || event.isComposing || !(control instanceof HTMLButtonElement) ||
      (control !== check && control.dataset.action !== 'retry-vacancy-source')) return;
    if (event.repeat || pending || pressed?.key === key) {
      event.preventDefault();
      return;
    }
    if (!event.defaultPrevented) pressed = { control, key };
  }, listeners);
  doc.addEventListener('keyup', event => {
    if (isTab(event)) tabbing = false;
    if (!pressed || pressed.key !== activationKey(event)) return;
    const released = pressed;
    pressed = undefined;
    pending?.release(released);
  }, { ...listeners, capture: true });
  doc.addEventListener('visibilitychange', () => {
    if (doc.hidden) { pressed = undefined; tabbing = false; }
  }, listeners);
  view.addEventListener('blur', () => { pressed = undefined; tabbing = false; }, listeners);
  check.addEventListener('click', event => {
    if (!pending && event.detail > 0 && doc.activeElement !== check) focusWithoutMovingReadingPosition(check);
    start(clickPress(event));
  }, listeners);
  example.addEventListener('click', () => {
    if (example.hidden) return;
    if (mode === 'supplied') definition.value = maintenanceDefinition;
    else name.value = 'Hotel openings';
    pages.value = mode === 'supplied' ? maintenancePages : hotelPages;
    invalidate();
    const first = mode === 'supplied' ? definition : name;
    focusWorkspaceControl(first, first.parentElement);
  }, listeners);
  back.addEventListener('click', options.back, listeners);
  focusWorkspaceControl(section.querySelector('h1')!);
  return { dispose() { clearPending(); lifecycle.abort(); section.remove(); } };
}
