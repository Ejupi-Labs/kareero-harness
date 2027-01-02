import { matches } from './campaign-cv-layout';
import { watchCvDecisionKeys } from './campaign-cv-decision-key';
import { focusWithoutMovingReadingPosition, focusWorkspaceControl } from './workspace-focus';
import './campaign-cv-photo-editor.css';

export type CvPhotoCrop = { x: number; y: number; side: number };
export type CvPhoto = { assetId: string; width: number; height: number; format: 'jpeg' | 'png'; orientation: number;
  mode: 'fit' | 'crop'; crop: CvPhotoCrop };
export type CvPhotoStage = { token: string; photo: CvPhoto; previewPng: string };
export type CvPhotoState = { outcome: 'ready'; generation: string | null; photo: CvPhoto | null; previewPng: string | null;
  canUndo: boolean; byteLength: number; contentDigest: string } |
  { outcome: 'missing'; generation: string; canUndo: false };
export type CvPhotoChange = { kind: 'use'; token: string; mode: 'fit' | 'crop'; crop: CvPhotoCrop } |
  { kind: 'remove' | 'undo' | 'clear' };
export type CvPhotoService = {
  open(): Promise<CvPhotoState>;
  stage(generation: string | null, source: 'choose' | 'edit'): Promise<CvPhotoStage | null>;
  change(generation: string | null, requestId: string, change: CvPhotoChange): Promise<CvPhotoState>;
  check(generation: string | null, requestId: string): Promise<CvPhotoState | null>;
  cancel(token: string): Promise<void>;
  retire(): void;
  /** Delete what is kept for this removal. Sent after the page which said so was left. */
  finish(generation: string): void;
};
type Options = { service: CvPhotoService; active(): boolean; makeId(): string;
  onChange(value: CvPhotoState | null): void; onBusy(busy: boolean): void;
  onRemovalSaid(generation: string): void;
  /** A change was asked for, which may answer the removal: nothing may be deleted for it. */
  onRemovalWithdrawn(): void };
type PendingChange = { generation: string | null; requestId: string; change: CvPhotoChange;
  initiator: HTMLButtonElement };

const svgNamespace = 'http://www.w3.org/2000/svg';
const drawingLongSide = 1_152_000;
let visit = 0;

function selectedRectangle(photo: CvPhoto) {
  const { x, y, side } = photo.crop;
  return photo.mode === 'crop' ? { x, y, width: side, height: side }
    : { x: 0, y: 0, width: photo.width, height: photo.height };
}
function centeredCrop(photo: CvPhoto): CvPhotoCrop {
  const side = Math.min(photo.width, photo.height);
  return { x: Math.floor((photo.width - side) / 2), y: Math.floor((photo.height - side) / 2), side };
}
function clampCrop(photo: CvPhoto, x: number, y: number, side: number): CvPhotoCrop {
  return { x: Math.max(0, Math.min(photo.width - side, Math.round(x))),
    y: Math.max(0, Math.min(photo.height - side, Math.round(y))), side };
}
function cropEquals(first: CvPhotoCrop, second: CvPhotoCrop) {
  return first.x === second.x && first.y === second.y && first.side === second.side;
}
// All products are bounded integers. Quantize the drawing and raster independently,
// keeping the selected source ratio for the drawing and the raster for PPI.
export function photoMetrics(photo: CvPhoto) {
  const { width, height } = selectedRectangle(photo);
  const long = Math.max(width, height), short = Math.min(width, height);
  const rasterLong = Math.min(long, 1200);
  const scaledShort = (value: number) => Math.max(1, Math.floor((2 * value * short + long) / (2 * long)));
  const raster = [rasterLong, scaledShort(rasterLong)];
  const drawing = [drawingLongSide, scaledShort(drawingLongSide)];
  if (height > width) { raster.reverse(); drawing.reverse(); }
  const ppi = raster.map((pixels, index) => pixels * 914400 / drawing[index]);
  const resolution = ppi.map(value => Math.round(value));
  const size = drawing.map(value => Number((value / 36000).toFixed(2))).join(' × ');
  const displayedPpi = resolution[0] === resolution[1] ? String(resolution[0]) : resolution.join(' × ');
  return `${size} mm · ${displayedPpi} PPI` + (ppi.some(value => value < 300) ? ' · Below 300 PPI may print less sharply.' : '');
}

// The words follow what the save kept: a replaced or removed picture stays for
// Undo, and a new crop uses the same picture.
const stillKept = 'A photo you removed is still kept for this CV. Undo can bring it back. ' +
  'When you leave this page, Kareero deletes this copy.';
/** The generation of a removal whose picture is still kept, which Undo can bring back. */
function keptRemoval(value: CvPhotoState | null) {
  return value?.outcome === 'ready' && !value.photo && value.canUndo ? value.generation : null;
}
const madeEarlier = ' Any preview or file you already made with the earlier photo still contains it.';
/** What one saved change did. Undo is spoken of only while the page offers it. */
function changeSaid(kind: CvPhotoChange['kind'], earlier: CvPhoto | null,
  value: Extract<CvPhotoState, { outcome: 'ready' }>) {
  const now = value.photo;
  // The same save deleted the picture which Undo left behind.
  if (kind === 'undo') return 'Previous photo choice restored.' + (earlier && now?.assetId !== earlier.assetId ?
    ' Kareero deleted the copy it kept of the photo chosen before Undo.' : '');
  if (kind === 'clear') return 'Photo removed from this CV.';
  if (kind === 'remove') return 'Photo removed from this CV.' + (value.canUndo ?
    ' Undo can bring it back while you compare layouts. When you leave this page, Kareero deletes the copy kept for this CV.' :
    '') + madeEarlier;
  if (earlier && now && earlier.assetId !== now.assetId) return 'Photo confirmed for this CV.' + (value.canUndo ?
    ' Kareero keeps the earlier photo so you can undo. Any other photo change deletes it.' : '') + madeEarlier;
  return 'Photo confirmed for this CV.';
}

export function mountCvPhotoEditor(host: HTMLElement, options: Options): () => void {
  const doc = host.ownerDocument;
  const { service } = options;
  const id = 'cv-photo-' + ++visit;
  let disposed = false, pending = false, reportedBusy: boolean | undefined;
  let state: CvPhotoState | null = null, staged: CvPhotoStage | null = null;
  let choice: CvPhoto | null = null, openedBy: HTMLButtonElement | null = null;
  let unresolved: PendingChange | null = null;
  let drag: { pointer: number; startX: number; startY: number; crop: CvPhotoCrop; scale: number } | null = null;
  function element<K extends keyof HTMLElementTagNameMap>(tag: K, words?: string, style?: string) {
    const node = doc.createElement(tag);
    if (words !== undefined) node.textContent = words;
    if (style) node.className = style;
    return node;
  }
  const panel = element('section', undefined, 'cv-photo-editor');
  const title = element('h3', 'Photo');
  title.id = id + '-title';
  panel.setAttribute('aria-labelledby', title.id);
  const current = () => !disposed && panel.parentElement === host && panel.isConnected && options.active();
  const keys = watchCvDecisionKeys(host, () => current() ? panel : null, () => true);

  function button(label: string, action: (control: HTMLButtonElement) => void, primary = false) {
    const control = element('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    control.type = 'button';
    control.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    });
    control.addEventListener('click', event => {
      if (!event.defaultPrevented && current() && !control.closest('[hidden], [inert]') &&
        control.getAttribute('aria-disabled') !== 'true') action(control);
    });
    return control;
  }
  function photoFrame(kind: 'effective' | 'staged') {
    const wrapper = element('div', undefined, 'cv-photo-frame cv-photo-frame-' + kind);
    const svg = doc.createElementNS(svgNamespace, 'svg');
    svg.setAttribute('role', 'img');
    const image = doc.createElementNS(svgNamespace, 'image');
    image.setAttribute('preserveAspectRatio', 'none');
    svg.append(image);
    wrapper.append(svg);
    return { wrapper, svg, image };
  }
  function setFrame(frame: ReturnType<typeof photoFrame>, photo: CvPhoto, png: string) {
    const { x, y, width, height } = selectedRectangle(photo);
    frame.svg.setAttribute('viewBox', `${x} ${y} ${width} ${height}`);
    const viewportScale = 512 / Math.max(width, height);
    frame.svg.setAttribute('width', String(width * viewportScale));
    frame.svg.setAttribute('height', String(height * viewportScale));
    frame.svg.setAttribute('aria-label', photo.mode === 'fit' ? 'Whole photo preview' : 'Cropped photo preview');
    frame.image.setAttribute('width', String(photo.width));
    frame.image.setAttribute('height', String(photo.height));
    const source = 'data:image/png;base64,' + png;
    if (frame.image.getAttribute('href') !== source) frame.image.setAttribute('href', source);
  }
  function clearFrame(frame: ReturnType<typeof photoFrame>) {
    frame.svg.removeAttribute('viewBox');
    frame.image.removeAttribute('href');
  }

  const effective = element('div', undefined, 'cv-photo-effective');
  const effectiveInfo = element('div', undefined, 'cv-photo-effective-info');
  const summary = element('p', 'Checking photo…', 'cv-photo-summary');
  const effectiveMetrics = element('p', '', 'cv-photo-metrics');
  const effectiveFrame = photoFrame('effective');
  const effectiveDetails = element('div');
  effectiveDetails.append(summary, effectiveMetrics);
  effectiveInfo.append(effectiveFrame.wrapper, effectiveDetails);
  effective.append(effectiveInfo);
  const effectiveActions = element('div', undefined, 'cv-photo-actions');
  const choose = button('Choose local photo', control => void select(control, 'choose'));
  const edit = button('Edit photo', control => void select(control, 'edit'));
  const replace = button('Replace photo', control => void select(control, 'choose'));
  const remove = button('Remove photo', control => void change({ kind: 'remove' }, control));
  const undo = button('Undo photo change', control => void change({ kind: 'undo' }, control));
  const clear = button('Continue without photo', control => void change({ kind: 'clear' }, control));
  effectiveActions.append(choose, edit, replace, remove, clear, undo);
  effective.append(effectiveActions);

  const editor = element('div', undefined, 'cv-photo-stage');
  const radios = element('fieldset', undefined, 'cv-photo-modes');
  radios.append(element('legend', 'Photo framing'));
  function mode(name: string, value: 'fit' | 'crop') {
    const input = element('input');
    input.type = 'radio'; input.name = id + '-mode'; input.value = value;
    const label = element('label');
    label.append(input, element('span', name));
    radios.append(label);
    input.addEventListener('change', () => {
      if (!current() || !choice || pending || unresolved || !input.checked) return;
      choice.mode = value;
      drag = null;
      updateStage();
      status.textContent = (value === 'fit' ? 'The whole photo will fit in the CV. ' : 'The square crop is active. ') + photoMetrics(choice);
    });
    return input;
  }
  const fit = mode('Fit whole photo', 'fit'), crop = mode('Crop photo', 'crop');
  const workArea = element('div', undefined, 'cv-photo-work');
  const stageFrame = photoFrame('staged');
  const stageMetrics = element('p', '', 'cv-photo-metrics');
  stageMetrics.id = id + '-metrics';
  stageFrame.svg.setAttribute('aria-describedby', stageMetrics.id);
  const cropControls = element('div', undefined, 'cv-photo-crop-controls');
  cropControls.setAttribute('role', 'group');
  cropControls.setAttribute('aria-label', 'Crop position and zoom');
  cropControls.append(element('p', 'Drag the photo or move the crop with the buttons.', 'hint'));
  const moveControls = element('div', undefined, 'cv-photo-moves');
  const moves = [
    ['left', -1, 0], ['right', 1, 0], ['up', 0, -1], ['down', 0, 1],
  ] as const;
  for (const [direction, dx, dy] of moves) {
    moveControls.append(button('Move crop ' + direction, () => moveCrop(direction, dx, dy)));
  }
  const zoomControls = element('div', undefined, 'cv-photo-actions');
  zoomControls.append(button('Zoom in', () => zoomCrop(true)), button('Zoom out', () => zoomCrop(false)),
    button('Reset crop', resetCrop));
  cropControls.append(moveControls, zoomControls);
  const framing = element('div');
  framing.append(stageMetrics, cropControls);
  workArea.append(stageFrame.wrapper, framing);
  editor.append(radios, workArea);
  const status = element('p', '', 'cv-photo-status');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  const editorActions = element('div', undefined, 'cv-photo-actions');
  const use = button('Use photo in this CV', control => {
    if (staged && choice) void change({ kind: 'use', token: staged.token, mode: choice.mode,
      crop: structuredClone(choice.crop) }, control);
  }, true);
  const cancel = button('Cancel', control => void dismiss(control));
  editorActions.append(use, cancel);
  const recovery = element('div', undefined, 'cv-photo-actions');
  const retryRead = button('Check photo', control => void read(control));
  const checkChange = button('Check photo change', control => void check(control), true);
  recovery.append(retryRead, checkChange);
  panel.append(title, effective, editor, status, editorActions, recovery);
  host.append(panel);

  function updateEffective() {
    const photo = state?.outcome === 'ready' ? state.photo : null;
    if (photo && state?.outcome === 'ready' && state.previewPng) {
      summary.textContent = photo.mode === 'fit' ? 'Fit whole photo' : 'Crop photo';
      effectiveMetrics.textContent = photoMetrics(photo);
      setFrame(effectiveFrame, photo, state.previewPng);
      effectiveFrame.wrapper.hidden = false;
    } else {
      effectiveFrame.wrapper.hidden = true;
      clearFrame(effectiveFrame);
      effectiveMetrics.textContent = '';
      summary.textContent = state?.outcome === 'missing' ? 'Photo unavailable' : state ? 'Photo off' :
        pending ? 'Checking photo…' : 'Photo choice unavailable';
    }
  }
  function updateStage() {
    if (!staged || !choice) return;
    fit.checked = choice.mode === 'fit';
    crop.checked = choice.mode === 'crop';
    cropControls.hidden = fit.checked;
    stageFrame.wrapper.classList.toggle('cv-photo-cropping', crop.checked);
    setFrame(stageFrame, choice, staged.previewPng);
    stageMetrics.textContent = photoMetrics(choice);
  }
  function syncBusy() {
    const busy = pending || !!staged || !!unresolved || state === null;
    if (busy === reportedBusy) return;
    reportedBusy = busy;
    options.onBusy(busy);
  }
  function render() {
    const editing = !!staged && !unresolved;
    editor.hidden = editorActions.hidden = !editing;
    effective.hidden = editing;
    fit.disabled = crop.disabled = pending;
    const included = state?.outcome === 'ready' && state.photo !== null;
    const missing = state?.outcome === 'missing';
    choose.hidden = !state || missing || included || !!unresolved;
    edit.hidden = remove.hidden = !included || !!unresolved;
    replace.hidden = (!included && !missing) || !!unresolved;
    clear.hidden = !missing || !!unresolved;
    undo.hidden = !state?.canUndo || !!unresolved;
    retryRead.hidden = state !== null || (pending && retryRead !== doc.activeElement);
    checkChange.hidden = !unresolved;
    const controls = panel.querySelectorAll('button');
    for (const control of controls) {
      if (pending) control.setAttribute('aria-disabled', 'true');
      else control.removeAttribute('aria-disabled');
    }
    if (editing) updateStage();
    syncBusy();
  }
  function logicalControl() {
    if (state?.outcome === 'missing') return replace;
    if (state?.outcome === 'ready') return state.photo ? edit : choose;
    return retryRead;
  }
  function focusAfter(previous: HTMLElement | null, wasFocused: boolean, target: HTMLElement) {
    if (!current() || !wasFocused || (doc.activeElement !== previous && doc.activeElement !== doc.body) ||
      target.closest('[hidden], [inert]')) return;
    if (doc.getSelection()?.isCollapsed === false) focusWithoutMovingReadingPosition(target);
    else focusWorkspaceControl(target, target.parentElement);
  }
  function hasFocus(control: HTMLElement | null) { return control !== null && doc.activeElement === control; }
  function publish(value: CvPhotoState | null) {
    state = structuredClone(value);
    updateEffective();
    options.onChange(structuredClone(state));
  }
  /** The page may delete a removed picture only after it has said what is kept. */
  function removalSaid(value: CvPhotoState) {
    const generation = keptRemoval(value);
    if (generation !== null) options.onRemovalSaid(generation);
  }
  function clearStage() {
    staged = null;
    choice = null;
    openedBy = null;
    drag = null;
    clearFrame(stageFrame);
    stageMetrics.textContent = '';
  }
  async function read(initiator: HTMLButtonElement | null = null) {
    if (!current() || pending) return;
    pending = true;
    status.textContent = 'Checking the saved photo…';
    updateEffective();
    render();
    try {
      const value = await service.open();
      if (!current()) return;
      pending = false;
      const focused = hasFocus(initiator);
      publish(value);
      status.textContent = value.outcome === 'missing' ? 'Replace the missing photo or continue without one before reviewing.' :
        keptRemoval(value) !== null ? stillKept : '';
      render();
      removalSaid(value);
      focusAfter(initiator, focused, logicalControl());
      return;
    } catch { /* Local paths and native diagnostics stay outside the workspace. */ }
    if (!current()) return;
    pending = false;
    publish(null);
    status.textContent = 'Could not verify the saved photo choice. Check it before reviewing this CV.';
    render();
  }
  async function select(initiator: HTMLButtonElement, source: 'choose' | 'edit') {
    if (pending || unresolved || staged || !state) return;
    pending = true;
    status.textContent = source === 'edit' ? 'Opening the retained photo…' : 'Waiting for a local photo…';
    render();
    try {
      const result = await service.stage(state.generation, source);
      if (!current()) return;
      pending = false;
      const focused = hasFocus(initiator);
      if (result === null) {
        status.textContent = 'Photo choice cancelled.';
        render();
        return;
      }
      staged = structuredClone(result);
      choice = structuredClone(result.photo);
      openedBy = initiator;
      status.textContent = 'Adjust the framing, then confirm the photo for this CV.';
      render();
      focusAfter(initiator, focused, choice.mode === 'crop' ? crop : fit);
      return;
    } catch { /* A failed capture leaves the effective edit intact. */ }
    if (!current()) return;
    pending = false;
    status.textContent = 'Could not open that photo. Your previous choice is still active.';
    render();
  }
  async function discardToken(token: string) {
    try { await service.cancel(token); } catch { /* The local proposal has no authority to commit itself. */ }
  }
  async function dismiss(initiator: HTMLElement) {
    if (!staged || unresolved || pending) return;
    const token = staged.token, returnTo = openedBy ?? logicalControl();
    const initiatedWithFocus = hasFocus(initiator);
    pending = true;
    drag = null;
    status.textContent = 'Closing the photo choice…';
    render();
    await discardToken(token);
    if (!current()) return;
    const focused = hasFocus(initiator) || (initiatedWithFocus && doc.activeElement === doc.body);
    clearStage();
    pending = false;
    status.textContent = 'Photo choice cancelled.';
    render();
    focusAfter(initiator, focused, returnTo);
  }
  panel.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || event.defaultPrevented || !current() || !staged || pending || unresolved) return;
    event.preventDefault();
    event.stopPropagation();
    if (doc.activeElement instanceof HTMLElement) void dismiss(doc.activeElement);
  });

  function adjustable() {
    return current() && !pending && !unresolved && choice?.mode === 'crop' ? choice : null;
  }
  function applyCrop(photo: CvPhoto, next: CvPhotoCrop) {
    if (cropEquals(photo.crop, next)) return false;
    photo.crop = next;
    updateStage();
    return true;
  }
  function moveCrop(direction: typeof moves[number][0], dx: number, dy: number) {
    const photo = adjustable();
    if (!photo) return;
    const { x, y, side } = photo.crop;
    const step = Math.max(1, Math.round(side / 10));
    const next = clampCrop(photo, x + dx * step, y + dy * step, side);
    const atEdge = direction === 'left' ? next.x === 0 : direction === 'right' ? next.x + side === photo.width :
      direction === 'up' ? next.y === 0 : next.y + side === photo.height;
    const edge = direction === 'up' ? 'top' : direction === 'down' ? 'bottom' : direction;
    const moved = applyCrop(photo, next);
    status.textContent = moved ? `Crop moved ${direction}.` + (atEdge ? ` ${edge[0].toUpperCase() + edge.slice(1)} edge reached.` : '') :
      `The crop is already at the ${edge} edge.`;
  }
  function zoomCrop(inward: boolean) {
    const photo = adjustable();
    if (!photo) return;
    const old = photo.crop, step = Math.max(1, Math.round(old.side * .15));
    const side = Math.max(64, Math.min(photo.width, photo.height, old.side + (inward ? -step : step)));
    const offset = Math.floor((old.side - side) / 2);
    const moved = applyCrop(photo, clampCrop(photo, old.x + offset, old.y + offset, side));
    status.textContent = (moved ? (inward ? 'Zoomed in. ' : 'Zoomed out. ') : inward ? 'Maximum zoom reached. ' : 'Minimum zoom reached. ') +
      photoMetrics(photo);
  }
  function resetCrop() {
    const photo = adjustable();
    if (!photo) return;
    applyCrop(photo, centeredCrop(photo));
    status.textContent = 'Crop reset to the centered square.';
  }
  stageFrame.svg.addEventListener('pointerdown', event => {
    const photo = adjustable();
    if (!photo || event.button !== 0 || event.isPrimary === false) return;
    const bounds = stageFrame.svg.getBoundingClientRect();
    if (bounds.width <= 0 || bounds.height <= 0) return;
    const scale = photo.crop.side / Math.min(bounds.width, bounds.height);
    drag = { pointer: event.pointerId, startX: event.clientX, startY: event.clientY,
      crop: structuredClone(photo.crop), scale };
    event.preventDefault();
    try { stageFrame.svg.setPointerCapture?.(event.pointerId); } catch { /* The pointer may already have ended. */ }
  });
  stageFrame.svg.addEventListener('pointermove', event => {
    const photo = adjustable();
    if (!photo || !drag || drag.pointer !== event.pointerId) return;
    const { x, y, side } = drag.crop;
    const next = clampCrop(photo, x - (event.clientX - drag.startX) * drag.scale,
      y - (event.clientY - drag.startY) * drag.scale, side);
    if (applyCrop(photo, next)) status.textContent = 'Crop repositioned.';
  });
  for (const kind of ['pointerup', 'pointercancel', 'lostpointercapture'] as const) {
    stageFrame.svg.addEventListener(kind, event => { if (drag?.pointer === event.pointerId) drag = null; });
  }

  function finish(value: CvPhotoState, request: PendingChange, initiator: HTMLButtonElement) {
    const focused = hasFocus(initiator);
    const earlier = state?.outcome === 'ready' ? state.photo : null;
    clearStage();
    pending = false;
    unresolved = null;
    publish(value);
    status.textContent = value.outcome === 'missing' ? 'The retained photo is unavailable. Recover the choice before reviewing.' :
      changeSaid(request.change.kind, earlier, value);
    render();
    if (request.change.kind === 'remove') removalSaid(value);
    focusAfter(initiator, focused, logicalControl());
  }
  async function change(proposal: CvPhotoChange, initiator: HTMLButtonElement) {
    if (!state || pending || unresolved) return;
    let request: PendingChange;
    try { request = { generation: state.generation, requestId: options.makeId(), change: structuredClone(proposal), initiator }; }
    catch {
      status.textContent = 'Could not start the photo change. Try again.';
      return;
    }
    options.onRemovalWithdrawn();
    pending = true;
    drag = null;
    status.textContent = 'Saving the photo choice…';
    render();
    try {
      const value = await service.change(request.generation, request.requestId, request.change);
      if (!current()) return;
      finish(value, request, initiator);
      return;
    } catch { /* A missing reply cannot establish whether the change took effect. */ }
    if (!current()) return;
    const focused = hasFocus(initiator);
    pending = false;
    unresolved = request;
    status.textContent = 'Photo change is unconfirmed. Check the original change before continuing.';
    render();
    focusAfter(initiator, focused, checkChange);
  }
  async function check(initiator: HTMLButtonElement) {
    if (pending || !unresolved) return;
    const request = unresolved;
    pending = true;
    status.textContent = 'Checking the original photo change…';
    render();
    try {
      const value = await service.check(request.generation, request.requestId);
      if (!current()) return;
      if (value !== null) {
        finish(value, request, initiator);
        return;
      }
      const returnTo = openedBy ?? request.initiator;
      if (staged) await discardToken(staged.token);
      if (!current()) return;
      // A negative receipt only establishes that this request is absent.
      // Re-read the current asset before returning any Save presentation.
      const observed = await service.open().catch(() => null);
      if (!current()) return;
      const focused = hasFocus(initiator);
      const unchanged = !!observed && matches(observed, state);
      clearStage();
      unresolved = null;
      pending = false;
      if (!unchanged) publish(observed);
      status.textContent = !observed ? 'Could not verify the saved photo. Check it before reviewing this CV.' :
        observed.outcome === 'missing' ? 'Replace the missing photo or continue without one before reviewing.' :
        (unchanged ? 'No photo change was recorded. Your previous choice is active.' :
          'The saved photo choice changed. Review the current CV before saving.') +
          (keptRemoval(observed) !== null ? ' ' + stillKept : '');
      render();
      if (observed) removalSaid(observed);
      const next = !unchanged || returnTo.closest('[hidden], [inert]') ? logicalControl() : returnTo;
      focusAfter(initiator, focused, next);
      return;
    } catch { /* Keep the same request available for a later explicit Check. */ }
    if (!current()) return;
    pending = false;
    status.textContent = 'Photo change is still unconfirmed. Check again before continuing.';
    render();
  }

  updateEffective();
  render();
  void read();
  return () => {
    if (disposed) return;
    disposed = true;
    keys();
    service.retire();
    clearStage();
    clearFrame(effectiveFrame);
    state = null;
    unresolved = null;
    panel.remove();
  };
}
