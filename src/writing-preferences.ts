import './writing-preferences.css';
import { revealWorkspaceControl } from './workspace-focus';
import { captureDocumentScroll } from './document-recovery-feedback';
import { holdOpenWording, unsavedWordingDeparture } from './unsaved-wording-departure';
import type {
  DirectionChange, DirectionOutcome, DirectionReference, DirectionRevision, DirectionSnapshot,
  MountWritingPreferences, WritingLanguage, WritingPreferenceAdapter,
} from './writing-preference-view-contract';

const languages: ReadonlyArray<[WritingLanguage, string]> = [['it', 'Italian'], ['fr-CH', 'Swiss French']];
const languageNames = (values: readonly WritingLanguage[]) =>
  languages.filter(([code]) => values.includes(code)).map(([, name]) => name).join(' and ');
const sameLanguages = (a: readonly WritingLanguage[], b: readonly WritingLanguage[]) =>
  a.length === b.length && a.every((value, index) => value === b[index]);
const sameChange = (a: DirectionChange, b: DirectionChange) =>
  a.operation === b.operation && a.action === b.action && a.base === b.base && a.text === b.text && sameLanguages(a.languages, b.languages);
const sameRevision = (ref: DirectionReference, revision: DirectionRevision) =>
  ref.id === revision.id && ref.state === revision.state && ref.confirmedAt === revision.confirmedAt &&
  sameLanguages(ref.languages, revision.languages) && (!('text' in ref) || ref.text === revision.text);
function includesRevision(snapshot: DirectionSnapshot, revision: DirectionRevision) {
  if (!snapshot.current) return false;
  const references = [snapshot.current, ...snapshot.previous].filter(ref => ref.id === revision.id);
  return references.length > 0 && references.every(ref => sameRevision(ref, revision));
}
function dateLabel(value: string) {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return 'Date unavailable';
  const utc = date.toISOString();
  return utc.slice(0, 10) + ' at ' + utc.slice(11, 19) + ' UTC';
}
const actionLabel = (action: DirectionChange['action']) => action === 'create' ? 'Save direction' : action === 'revise' ? 'Revise direction' : 'Withdraw direction';
const preparation = 'Choose “Prepare local letter” to use a supported direction in the selected languages. Reviewed letters and career facts stay unchanged.';
const scope = 'Saved for this applicant across goals. ' + preparation;
const beforeSave = 'When you save a direction, it stays with this applicant across goals. ' + preparation;
const withdrawnConflict = 'The saved direction is already withdrawn. Your requested withdrawal conflicted with that change.';
let nextView = 0;

// Words handed to storage whose result is not known, by applicant. They outlive the
// page which submitted them, in memory only, and share the adapter's lifetime.
const unsavedSubmissions = new WeakMap<WritingPreferenceAdapter, Map<string, DirectionChange>>();
// Storage also records a change which it refused as a conflict. That one is not what is saved now.
const storageRefused = (snapshot: DirectionSnapshot, { operation, text, languages }: DirectionChange) =>
  snapshot.recentChange?.operation === operation && snapshot.pending?.operation !== operation &&
  !!snapshot.current && !(snapshot.current.state === 'current' && snapshot.current.text === text &&
    sameLanguages([...snapshot.current.languages].sort(), [...languages].sort()));
const storageHolds = (snapshot: DirectionSnapshot, change: DirectionChange) => !storageRefused(snapshot, change) &&
  (snapshot.pending?.operation === change.operation || snapshot.recentChange?.operation === change.operation);
// The name must match where the words are looked up. A version they started from
// must also be in this history. Without one, nothing may be saved yet.
const startedHere = (snapshot: DirectionSnapshot, change: DirectionChange) => change.base === null
  ? !snapshot.current
  : [snapshot.current, ...snapshot.previous].some(reference => reference?.id === change.base);

type Proposal = Omit<DirectionChange, 'operation'>;
type ConfirmedChange = { revision: DirectionRevision; checked: boolean; action: DirectionChange['action'] };
type SourceReturn = (focus?: boolean, preserve?: boolean, returnRevision?: string) => void;
function confirmedStatus(action: DirectionChange['action'], checked: boolean) {
  if (!checked) return actionLabel(action) + ': original change confirmed.';
  return (action === 'withdraw' ? 'The original withdrawal was confirmed.' : 'The original change was saved.') + ' The current state is shown separately.';
}
function validText(text: string) {
  return text.trim().length > 0 && [...text].length <= 2000 &&
    !/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\uD800-\uDFFF]/u.test(text);
}

export const mountWritingPreferences: MountWritingPreferences = (host, options) => {
  const { adapter } = options;
  const doc = host.ownerDocument;
  const prefix = 'writing-preferences-' + ++nextView;
  const make = <K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, className?: string): HTMLElementTagNameMap[K] => {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  };
  const page = make('section', undefined, 'writing-preferences');
  const heading = make('h1', 'Writing preferences'); heading.id = prefix + '-heading'; heading.tabIndex = -1;
  page.setAttribute('aria-labelledby', heading.id);
  const context = make('p', '', 'writing-preferences-context'); context.id = prefix + '-applicant';
  const status = make('p', '', 'writing-preferences-status'); status.setAttribute('role', 'status'); status.setAttribute('aria-atomic', 'true');
  const body = make('div', undefined, 'writing-preferences-body');
  const footer = make('div', undefined, 'writing-preferences-actions');
  let alive = true, visit: string | null = null, serial = 0, busy = false, focusVersion = 0, readingVersion = 0, descriptionSequence = 0;
  let windowFocusVersion = 0;
  let state: DirectionSnapshot | null = null;
  let proposal: Proposal | null = null;
  let pending: DirectionChange | null = null;
  let confirmed: ConfirmedChange | null = null;
  // What the words in hand started from, and whether storage has them now.
  let opened: Pick<Proposal, 'text' | 'languages'> = { text: '', languages: [] };
  let saving = false;
  // Who this visit is for, and the submitted change whose words are in hand.
  let applicant = '', inHand: string | null = null;
  const submissions = unsavedSubmissions.get(adapter) ?? new Map<string, DirectionChange>();
  unsavedSubmissions.set(adapter, submissions);
  function forget(operation: string | null) {
    for (const [name, change] of submissions) if (change.operation === operation) submissions.delete(name);
    if (inHand === operation) inHand = null;
  }
  const listeners = new AbortController();
  const opening = new AbortController();
  const button = (label: string, handler: (control: HTMLButtonElement) => void, primary = false) => {
    const control = make('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    control.type = 'button';
    control.addEventListener('click', () => { if (alive && !control.disabled && control.getAttribute('aria-disabled') !== 'true') handler(control); });
    return control;
  };
  function leave(returnToParent: (restoreFocus: boolean) => void) {
    // Removing the page also removes its focused control. Remember which
    // surface owned focus while the user's action is still on the page.
    const restoreFocus = !doc.hidden && doc.hasFocus() && (page.contains(doc.activeElement) || doc.activeElement === doc.body);
    dispose();
    returnToParent(restoreFocus);
  }
  // A change waiting on storage, or already held there, is not lost by leaving.
  function unsavedWording() {
    if (saving) return false;
    if (pending) return pending.action !== 'withdraw' && state?.pending?.operation !== pending.operation &&
      state?.recentChange?.operation !== pending.operation;
    if (!proposal || proposal.action === 'withdraw') return false;
    return proposal.text !== opened.text ||
      !!proposal.text && !sameLanguages([...proposal.languages].sort(), [...opened.languages].sort());
  }
  const unsaved = unsavedWordingDeparture({
    host, panel: page, identity: prefix,
    unsaved: unsavedWording,
    held: () => null,
    discarded: () => forget(inHand),
    atStake: () => [proposal?.text, proposal?.languages.join(), pending],
    focusWording: () => (body.querySelector<HTMLElement>('textarea:not(:disabled)') ??
      [...body.querySelectorAll('h2')].pop() ?? heading).focus(),
  });
  const back = button('Back', () => unsaved.requestLeave(() => leave(options.onReturn)));
  back.setAttribute('aria-label', options.origin === 'settings' ? 'Back to Settings' : 'Back to Cover letter preparation');
  footer.append(back);
  page.append(heading, context, status, body, footer, unsaved.leavePanel);
  host.replaceChildren(page);
  // Using another control of the page answers an open question.
  for (const type of ['click', 'input', 'change']) page.addEventListener(type, event => {
    const target = event.target;
    // The text already reports each edit as input. Its change arrives only as focus leaves,
    // which includes focus moving to the question.
    if (!(target instanceof Element) || unsaved.leavePanel.contains(target) ||
        type === 'change' && target instanceof HTMLTextAreaElement ||
        type === 'click' && !target.closest('button:not([aria-disabled="true"]):not(:disabled)')) return;
    unsaved.withdraw();
  }, { capture: true, signal: listeners.signal });
  const releaseOpenWording = holdOpenWording(page, {
    requestLeave: next => unsaved.requestLeave(next), atStake: unsaved.atStake, close: () => leave(options.onReturn),
  });
  const releaseDeparture = options.workspace?.holdLeave(unsaved.departure);
  heading.focus();
  doc.addEventListener('focusin', () => { focusVersion++; }, { signal: listeners.signal });
  for (const event of ['wheel', 'touchmove', 'scroll', 'selectionchange', 'pointerdown']) {
    doc.addEventListener(event, () => { readingVersion++; }, { capture: true, signal: listeners.signal });
  }
  // Return activates a focused button on keydown. A review hands focus to a
  // different button before keyup, so the same physical press must stay spent.
  const pressedReturns = new Set<string>();
  const returnKey = (event: KeyboardEvent) => event.code === 'NumpadEnter' || event.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD
    ? 'NumpadEnter' : 'Enter';
  const inputOptions = { capture: true, signal: listeners.signal };
  doc.addEventListener('keydown', event => {
    const target = event.target;
    if (event.key === 'Enter' && !event.isComposing && target instanceof HTMLElement && target === doc.activeElement && page.contains(target)) {
      const key = returnKey(event);
      const held = event.repeat || pressedReturns.has(key);
      pressedReturns.add(key);
      if (held && target instanceof HTMLButtonElement) { event.preventDefault(); return; }
    }
    readingVersion++;
  }, inputOptions);
  doc.addEventListener('keyup', event => {
    if (event.key === 'Enter') pressedReturns.delete(returnKey(event));
  }, inputOptions);
  doc.defaultView?.addEventListener('blur', event => {
    pressedReturns.clear();
    if (event.target === event.currentTarget) windowFocusVersion++;
  }, { signal: listeners.signal });
  doc.addEventListener('visibilitychange', () => {
    if (doc.hidden) { pressedReturns.clear(); windowFocusVersion++; }
  }, inputOptions);

  function retire() {
    const old = visit; visit = null;
    opening.abort();
    if (old) adapter.retire(old);
  }
  // Leaving with nothing at stake means that the person has emptied the words, typed them back
  // to the saved direction or left it unchanged. Older words must not return over that.
  function forgetSettledWords() {
    if (!saving && inHand && !unsavedWording()) forget(inHand);
  }
  function dispose() {
    if (!alive) return;
    forgetSettledWords();
    alive = false; serial++; listeners.abort(); retire();
    releaseDeparture?.(); releaseOpenWording(); unsaved.dispose();
    pressedReturns.clear(); state = null; proposal = null; pending = null; confirmed = null; page.remove();
  }
  function unavailable() {
    saving = false; unsaved.withdraw();
    const owned = body.contains(doc.activeElement);
    // Words submitted from this page were already on it, and stay readable.
    const words = inHand && unsavedWording() ? proposal ?? pending : null;
    if (inHand && !words && !busy) forget(inHand);
    serial++; retire(); state = null; proposal = null; pending = null; confirmed = null; busy = false; inHand = null;
    context.textContent = '';
    const kept = !words ? [] : [make('p', 'Kareero could not confirm that this direction was saved. You can select and copy your words. Until you close Kareero, it shows them again if it can verify this applicant and they were not saved.'),
      wording(words.text), make('p', languageNames(words.languages), 'writing-preferences-meta')];
    body.replaceChildren(make('p', 'Kareero could not verify the current applicant or writing preferences. You can open Career profile to check applicant setup.'),
      ...kept, button('Open Career profile', () => leave(options.onCareerProfile), true));
    status.textContent = 'Writing preferences are unavailable.';
    if (owned) heading.focus({ preventScroll: true });
  }
  // No visit exists here, so nothing personal is shown. An action is offered
  // only for storage it can change and again after an attempt that may be repeated.
  function withoutStorage(kind: 'not_set_up' | 'interrupted' | 'failed' | 'refused', focus: boolean, finishing = false) {
    const refused = kind === 'refused';
    const act = finishing || kind === 'interrupted'
      ? button('Finish the interrupted save', control => void createOrFinish(control, true), true)
      : button('Set up writing preferences', control => void createOrFinish(control, false), true);
    const text = refused
      ? 'Kareero found writing storage for this applicant that it cannot use. It was left unchanged.'
      : kind === 'interrupted'
        ? 'Kareero stopped while saving a writing direction. Your saved directions and earlier letters are unavailable until that save is finished. Finishing completes the change you confirmed if it had reached storage.'
        : kind === 'failed'
          ? finishing
            ? 'Kareero could not confirm that the save was finished. You can try again, or open Career profile to check applicant setup.'
            : 'Kareero could not confirm that writing preferences were set up. You can try again, or open Career profile to check applicant setup.'
          : 'Kareero found no saved writing directions for this applicant. Setting up creates empty storage on this computer. It does not change your profile or letters.';
    context.textContent = '';
    body.replaceChildren(make('p', text), refused
      ? button('Open Career profile', () => leave(options.onCareerProfile), true)
      : actions(act, ...(kind === 'failed' ? [button('Open Career profile', () => leave(options.onCareerProfile))] : [])));
    status.textContent = refused ? 'Writing preferences cannot be used.'
      : kind === 'interrupted' ? 'A save did not finish.'
        : kind === 'failed' ? finishing ? 'The save is still unfinished.' : 'Setup did not finish.' : 'Writing preferences are not set up.';
    if (focus) (refused ? heading : act).focus({ preventScroll: true });
  }
  // Both actions open a new visit. Finishing from a shown pending change first
  // leaves the visit that showed it.
  async function createOrFinish(control: HTMLButtonElement, finishing: boolean) {
    if (busy || (visit && !finishing)) return;
    const ticket = ++serial;
    const owns = markBusy(control, finishing ? 'Finishing the interrupted save…' : 'Setting up writing preferences…');
    saving = finishing;
    if (visit) { adapter.retire(visit); visit = null; }
    let value: Awaited<ReturnType<typeof adapter.setUp>> | undefined;
    try { value = await (finishing ? adapter.finishSave(opening.signal) : adapter.setUp(opening.signal)); }
    catch { /* An interrupted attempt is not confirmed. */ }
    if (!alive || serial !== ticket || opening.signal.aborted) { if (value?.kind === 'available') adapter.retire(value.visit); return; }
    busy = false; saving = false;
    const owned = owns();
    if (value?.kind !== 'available') {
      state = null; proposal = null; pending = null; confirmed = null;
      withoutStorage(value?.kind === 'refused' ? 'refused' : 'failed', owned, finishing); return;
    }
    visit = value.visit; state = value.snapshot; pending = state.pending; confirmed = null;
    applicant = value.applicantLabel;
    context.textContent = 'Applicant · ' + applicant;
    status.textContent = finishing
      ? 'The interrupted save is finished. Check the direction shown here. A change that had not reached storage needs to be entered again.'
      : 'Writing preferences are set up.';
    home(owned);
    giveBack(owned);
  }
  // A submitted direction which storage does not hold returns to the field.
  function giveBack(focus: boolean) {
    const change = submissions.get(applicant);
    if (!state || !change) return;
    if (storageHolds(state, change)) { forget(change.operation); return; }
    // A refusal which this history records is this applicant's own, whatever it started from.
    const refused = storageRefused(state, change);
    if (pending || !refused && !startedHere(state, change)) return;
    const current = state.current;
    // A refused change is reviewed against what is saved now.
    const base = refused ? current!.id : change.base;
    opened = current?.state === 'current' && current.id === base
      ? { text: current.text, languages: current.languages } : { text: '', languages: [] };
    proposal = { action: refused ? 'revise' : change.action, base, text: change.text, languages: [...change.languages] };
    inHand = change.operation;
    form(focus);
    status.textContent = refused
      ? 'This direction was not saved, because the saved direction changed. Review it to save it again.'
      : 'This direction was not saved. Review it to save it again.';
  }
  function actions(...controls: HTMLElement[]) {
    const group = make('div', undefined, 'writing-preferences-actions'); group.append(...controls); return group;
  }
  function title(text: string) { const result = make('h2', text); result.tabIndex = -1; return result; }
  function wording(text: string) { return make('p', text, 'writing-preferences-wording'); }
  function snapshotCard(value: DirectionRevision, label: string) {
    const section = make('section', undefined, 'writing-preferences-card');
    const cardHeading = make('h3', label);
    const metadata = make('p', 'Entered by you · ' + languageNames(value.languages) + ' · Confirmed ' + dateLabel(value.confirmedAt), 'writing-preferences-meta');
    section.append(cardHeading, wording(value.text), metadata); return section;
  }
  function scopeDescription(value: Proposal | DirectionChange) {
    const description = make('div', undefined, 'writing-preferences-review');
    description.id = prefix + '-scope-' + ++descriptionSequence;
    description.append(make('p', actionLabel(value.action), 'writing-preferences-meta'), wording(value.text),
      make('p', languageNames(value.languages)));
    if (value.action === 'withdraw') {
      description.append(make('p', 'Withdraws this saved direction for the current applicant across goals. New local letters will stop using this direction. Reviewed letters and career facts stay unchanged.'),
        make('p', 'The withdrawn direction stays in the original history.'));
    } else {
      description.append(make('p', beforeSave));
      const current = state?.current;
      if (value.action === 'revise' && current?.state === 'withdrawn' && current.id === value.base) {
        description.append(make('p', 'Confirming this direction will save a new current direction for this applicant. The withdrawn version stays in history.'));
      }
    }
    return description;
  }
  // Focus transfer after a reply belongs to the exact initiating control. A reader
  // who moved or selected text keeps the old passage until they choose to move on.
  function watch(control: Element | null) {
    const focus = focusVersion, reading = readingVersion;
    return () => doc.activeElement === control && focusVersion === focus && readingVersion === reading
      && (doc.getSelection()?.isCollapsed ?? true);
  }
  function show(nodes: HTMLElement[], destination?: HTMLElement, preserve = false) {
    if (preserve) {
      // Keep the text nodes a person may be reading or selecting. The earlier
      // review cannot act again; the freshly settled state follows it.
      for (const control of body.querySelectorAll('button, input, textarea')) {
        if (control instanceof HTMLButtonElement) control.setAttribute('aria-disabled', 'true');
        else (control as HTMLInputElement | HTMLTextAreaElement).disabled = true;
      }
      body.append(...nodes);
    } else body.replaceChildren(...nodes);
    if (destination) destination.focus();
  }
  function clearStatus() { status.textContent = ''; }
  function sourceButton(ref: DirectionReference, label?: string, returnTo: SourceReturn = home) {
    const control = button('View source', target => void openSource(ref, target, returnTo));
    if (label) control.setAttribute('aria-label', 'View source · ' + label);
    return control;
  }
  function home(focus = false, preserve = false, returnRevision?: string) {
    if (!state) return;
    proposal = null;
    if (pending) { showPending(focus, preserve); return; }
    const current = state.current;
    const label = current ? current.state === 'current' ? 'Current' : 'Withdrawn' : 'No saved preferences';
    const name = title(label);
    const nodes: HTMLElement[] = [];
    const sources = new Map<string, HTMLButtonElement>();
    let destination = name;
    const original = confirmed?.revision;
    const originalLabel = confirmed?.checked ? 'Checked change' : 'Original change';
    const originalIndex = original && original.id !== current?.id ? state.previous.findIndex(ref => ref.id === original.id) : -1;
    if (original && originalIndex >= 0) {
      const section = make('section', undefined, 'writing-preferences-history');
      const resultHeading = title(originalLabel);
      const versionLabel = 'Previous version ' + (originalIndex + 1);
      const source = sourceButton(original, originalLabel + ' · ' + versionLabel + ' · confirmed ' + dateLabel(original.confirmedAt));
      section.append(resultHeading, snapshotCard(original, versionLabel + (original.state === 'withdrawn' ? ' · Withdrawn' : '')), actions(source));
      nodes.push(section);
      sources.set(original.id, source);
      destination = resultHeading;
    }
    nodes.push(name, make('p', current?.state === 'current' ? scope : current
      ? 'This applicant’s earlier direction remains in their history across goals. New local letters use the regular style.'
      : beforeSave));
    if (current) {
      const isOriginal = original?.id === current.id;
      const currentSource = sourceButton(current, isOriginal ? originalLabel + ' · ' + label : undefined);
      sources.set(current.id, currentSource);
      nodes.push(snapshotCard(current, current.state === 'current' ? 'General direction' : 'Previous direction'));
      if (isOriginal) nodes.push(make('p', originalLabel + ' is the ' + label.toLowerCase() + ' direction shown here.'));
      if (current.state === 'current') {
        nodes.push(actions(button('Edit direction', () => edit(current), true),
          currentSource, button('Withdraw direction', () => {
            proposal = { action: 'withdraw', base: current.id, text: current.text, languages: [...current.languages] };
            review();
          })));
      } else nodes.push(make('p', 'This direction is withdrawn. Its original wording remains in history.'), actions(currentSource, button('Add a writing preference', () => edit(current, true), true)));
    } else nodes.push(make('p', 'Choose one general direction for how you want to write cover letters.'),
      actions(button('Add a writing preference', () => edit(null, true), true)));
    const recent = state.recentChange;
    if (recent) {
      const observed = state;
      const check = button('Check last change', control => {
        if (busy || pending || !visit || state !== observed) return;
        confirmed = null;
        pending = recent;
        void settle(control, true);
      });
      nodes.push(actions(check));
    }
    if (state.previous.length) {
      const history = make('section', undefined, 'writing-preferences-history');
      history.append(make('h2', originalIndex >= 0 ? 'Other previous versions' : 'Previous versions'));
      for (const [index, ref] of state.previous.entries()) {
        if (sources.has(ref.id)) continue;
        const version = 'Previous version ' + (index + 1);
        const identification = version + ' · ' + (ref.state === 'withdrawn' ? 'Withdrawn · ' : '') + 'Confirmed ' + dateLabel(ref.confirmedAt);
        const source = sourceButton(ref, identification); sources.set(ref.id, source);
        const row = make('div', undefined, 'writing-preferences-history-row');
        row.append(make('p', identification + ' · ' + languageNames(ref.languages)), source); history.append(row);
      }
      if (history.childElementCount > 1) nodes.push(history);
    }
    const target = returnRevision ? sources.get(returnRevision) : focus ? destination : undefined;
    show(nodes, target, preserve);
    return target;
  }
  // Native heading focus can leave the preceding confirmation above the
  // viewport. Keep both passages and the existing heading outline in view
  // where they fit, without moving an already visible taller result.
  function revealConfirmation(destination: HTMLElement) {
    const view = doc.defaultView;
    if (!view || doc.hidden || !doc.hasFocus() || doc.activeElement !== destination || doc.getSelection()?.isCollapsed === false) return;
    const result = destination.getBoundingClientRect(), message = status.getBoundingClientRect();
    if (!result.height || !message.height) return;
    const viewport = view.visualViewport;
    const first = viewport?.offsetTop ?? 0;
    const height = viewport?.height ?? view.innerHeight;
    if (!height) return;
    const last = first + height;
    const outline = 6;
    let top = result.top - outline, bottom = result.bottom + outline;
    const combinedTop = Math.min(top, message.top), combinedBottom = Math.max(bottom, message.bottom);
    const spare = height - (combinedBottom - combinedTop);
    if (spare >= 0) {
      const clearance = Math.min(9, spare / 2);
      top = combinedTop - clearance;
      bottom = combinedBottom + clearance;
    }
    const distance = top < first ? Math.floor(top - first) : bottom > last ? Math.ceil(bottom - last) : 0;
    if (distance) (doc.scrollingElement ?? doc.documentElement).scrollTop += distance;
  }
  function edit(base: DirectionRevision | null, fresh = false) {
    clearStatus();
    opened = { text: fresh ? '' : base?.text ?? '', languages: fresh ? [] : [...base?.languages ?? []] };
    proposal = { action: base ? 'revise' : 'create', base: base?.id ?? null,
      text: opened.text, languages: [...opened.languages] };
    form();
  }
  function form(focus = true) {
    if (!proposal) return;
    const draft = proposal;
    const name = title('Choose your writing direction');
    const field = make('textarea'); field.id = prefix + '-wording'; field.rows = 5; field.value = draft.text;
    const fieldLabel = make('label', 'Direction'); fieldLabel.htmlFor = field.id;
    const hint = make('p', 'For shorter sentences, enter “Use short sentences”, “Usa frasi brevi” or “Utilisez des phrases courtes”, with or without a final period. Other wording is saved for reference. Up to 2,000 characters, including line breaks.', 'hint'); hint.id = prefix + '-hint';
    field.setAttribute('aria-describedby', hint.id);
    const choices = make('fieldset'); choices.append(make('legend', 'Languages for this direction'));
    for (const [code, label] of languages) {
      const item = make('div', undefined, 'writing-preferences-language');
      const check = make('input'); check.type = 'checkbox'; check.value = code; check.checked = draft.languages.includes(code);
      check.id = prefix + '-language-' + code;
      const caption = make('label', label); caption.htmlFor = check.id;
      check.addEventListener('focus', () => {
        if (alive && doc.activeElement === check && doc.getSelection()?.isCollapsed !== false) {
          revealWorkspaceControl(check, item);
        }
      });
      check.addEventListener('change', update);
      item.append(check, caption); choices.append(item);
    }
    const validation = make('p', '', 'writing-preferences-validation'); validation.id = prefix + '-validation';
    field.setAttribute('aria-describedby', hint.id + ' ' + validation.id);
    const next = button('Review direction', () => review(), true);
    function update() {
      draft.text = field.value;
      draft.languages = languages.filter(([code]) => [...choices.querySelectorAll('input')].some(input => input.value === code && input.checked)).map(([code]) => code);
      const valid = validText(draft.text);
      next.disabled = !valid || !draft.languages.length;
      validation.textContent = draft.text && !valid ? 'Enter meaningful text with at most 2,000 characters and no control characters other than line breaks.' : '';
      field.setAttribute('aria-invalid', String(!!draft.text && !valid));
    }
    field.addEventListener('input', update); update();
    show([name, make('p', beforeSave), fieldLabel, hint, field, validation, choices, actions(next, button('Cancel', () => unsaved.requestLeave(() => { forgetSettledWords(); clearStatus(); home(true); })))], focus ? field : undefined);
  }
  function review() {
    if (!proposal || !validText(proposal.text) || !proposal.languages.length) return;
    clearStatus();
    const draft = proposal;
    const name = title(draft.action === 'withdraw' ? 'Review withdrawal' : 'Review your direction');
    const description = scopeDescription(draft);
    const confirm = button(draft.action === 'withdraw' ? 'Confirm withdrawal' : 'Save direction', control => {
      if (busy || pending || !visit || !proposal) return;
      confirmed = null;
      pending = { ...draft, languages: [...draft.languages], operation: options.makeOperationId() };
      void settle(control, false);
    }, true);
    confirm.setAttribute('aria-describedby', context.id + ' ' + description.id);
    const nodes: HTMLElement[] = [name];
    if (draft.action === 'revise' && state?.current) nodes.push(snapshotCard(state.current, state.current.state === 'withdrawn' ? 'Previously withdrawn' : 'Previously confirmed'));
    nodes.push(description, actions(confirm, button(draft.action === 'withdraw' ? 'Cancel' : 'Back to edit', () => {
      if (draft.action === 'withdraw') home(true); else form();
    })));
    show(nodes, confirm);
  }
  function showPending(focus = false, preserve = false) {
    if (!pending) return;
    const description = scopeDescription(pending);
    const name = title('Change unconfirmed');
    const check = button('Check this change', control => void settle(control, true), true);
    check.setAttribute('aria-describedby', context.id + ' ' + description.id);
    // Only a change the store itself holds as pending can be finished.
    const finishable = state?.pending?.operation === pending.operation;
    const finishIt = button('Finish this change', control => void createOrFinish(control, true));
    finishIt.setAttribute('aria-describedby', context.id + ' ' + description.id);
    show([name, description, make('p', finishable
      ? 'Check the original request to learn whether it was saved. If its save stopped, you can finish it.'
      : 'Check the original request to learn whether it was saved.'),
      actions(check, ...(finishable ? [finishIt] : []))], focus ? check : undefined, preserve);
  }
  function showConflict(focus: boolean, preserve = false) {
    if (!pending) return;
    const description = scopeDescription(pending);
    const compare = button('Compare with saved direction', control => void compareCurrent(control), true);
    compare.setAttribute('aria-describedby', context.id + ' ' + description.id);
    show([title('A different direction was saved'), description,
      make('p', 'Your intended change is retained. Read the current saved direction before deciding again.'), actions(compare)], focus ? compare : undefined, preserve);
  }
  function preservePassage(owned: boolean) {
    const selection = doc.getSelection();
    return !owned && (body.contains(doc.activeElement) || !!selection && !selection.isCollapsed && body.contains(selection.anchorNode));
  }
  function markBusy(control: HTMLElement, message: string) {
    busy = true;
    for (const action of body.querySelectorAll('button')) action.setAttribute('aria-disabled', 'true');
    status.textContent = message;
    return watch(control);
  }
  async function settle(control: HTMLButtonElement, checking: boolean) {
    if (!visit || !pending || busy) return;
    const currentVisit = visit, change = pending, ticket = ++serial;
    const owns = markBusy(control, checking ? 'Checking the original change…' : 'Saving your change…');
    saving = true;
    // Keep new wording before waiting: the person may leave, and no reply may come.
    if (!checking && change.action !== 'withdraw') {
      submissions.set(applicant, change); inHand = change.operation;
    }
    const position = captureDocumentScroll(doc), windowFocus = windowFocusVersion;
    let reply: DirectionOutcome | undefined;
    try { reply = await (checking ? adapter.check(currentVisit, change) : adapter.commit(currentVisit, change)); }
    catch { /* An interrupted reply has no confirmed outcome. */ }
    if (!alive || serial !== ticket || visit !== currentVisit) {
      // A page which was left cannot be repainted, but a saved change needs no words kept.
      if (reply?.kind === 'settled' && sameChange(reply.receipt.change, change)) forget(change.operation);
      return;
    }
    busy = false; saving = false;
    const owned = owns(), preserve = preservePassage(owned);
    if (reply?.visit === currentVisit && reply.kind === 'unavailable') { unavailable(); return; }
    if (!checking && reply?.visit === currentVisit && reply.kind === 'busy' && sameChange(reply.change, change)) {
      // The review stays as it was, with the typed wording behind "Back to edit".
      pending = null;
      for (const action of body.querySelectorAll('button')) action.removeAttribute('aria-disabled');
      status.textContent = 'Kareero is busy with another operation. Nothing was saved. You can try again.';
      return;
    }
    if (reply?.visit === currentVisit && reply.kind === 'conflict' && sameChange(reply.change, change)) {
      status.textContent = 'The saved direction changed.';
      showConflict(owned, preserve); return;
    }
    if (reply?.kind === 'settled' && reply.visit === currentVisit && sameChange(reply.receipt.change, change)
      && reply.receipt.revision.text === change.text && sameLanguages(reply.receipt.revision.languages, change.languages)
      && reply.receipt.revision.state === (change.action === 'withdraw' ? 'withdrawn' : 'current')
      && reply.receipt.revision.id !== change.base
      && reply.snapshot.pending?.operation !== change.operation
      && includesRevision(reply.snapshot, reply.receipt.revision)) {
      state = reply.snapshot; pending = reply.snapshot.pending;
      forget(change.operation);
      const revision = reply.receipt.revision;
      confirmed = checking || revision.id !== state.current?.id ? { revision, checked: checking, action: change.action } : null;
      const ownsResult = owned && doc.hasFocus() && !doc.hidden && windowFocusVersion === windowFocus && position.unchanged();
      const preserveResult = preservePassage(ownsResult);
      status.textContent = confirmedStatus(change.action, checking);
      const destination = home(ownsResult, preserveResult);
      if (ownsResult && destination) revealConfirmation(destination);
      return;
    }
    status.textContent = 'The outcome of this change is unconfirmed.';
    showPending(owned, preserve);
  }
  async function compareCurrent(control: HTMLButtonElement) {
    if (!visit || !pending || busy) return;
    const currentVisit = visit, intent = pending, ticket = ++serial;
    const owns = markBusy(control, 'Reading the saved direction…');
    let response: Awaited<ReturnType<typeof adapter.current>> | undefined;
    try { response = await adapter.current(currentVisit); } catch { /* Keep the intent for another explicit comparison. */ }
    if (!alive || serial !== ticket || visit !== currentVisit) return;
    busy = false;
    const owned = owns(), preserve = preservePassage(owned);
    if (response?.kind === 'unavailable' && response.visit === currentVisit) { unavailable(); return; }
    if (!response || response.kind !== 'available' || response.visit !== currentVisit || !response.snapshot.current || response.snapshot.pending) {
      status.textContent = 'The saved direction could not be confirmed.'; showConflict(owned, preserve); return;
    }
    state = response.snapshot; confirmed = null;
    clearStatus();
    if (intent.action === 'withdraw' && state.current?.state === 'withdrawn') status.textContent = withdrawnConflict;
    showComparison(intent, owned, preserve);
  }
  function showComparison(intent: DirectionChange, focus = false, preserve = false, returnRevision?: string) {
    const saved = state?.current;
    if (!saved || !pending) return;
    const alreadyWithdrawn = saved.state === 'withdrawn' && intent.action === 'withdraw';
    const name = title(alreadyWithdrawn ? 'Already withdrawn' : 'Compare both directions');
    const source = sourceButton(saved, 'saved direction', (focus, preserve, revision) => showComparison(intent, focus, preserve, revision));
    const description = scopeDescription(intent);
    description.prepend(make('h3', 'Your intended change'));
    const nodes = [name, snapshotCard(saved, saved.state === 'withdrawn' ? 'Saved direction · Withdrawn' : 'Saved direction'), description];
    if (alreadyWithdrawn) {
      nodes.push(make('p', 'This saved direction is withdrawn. The previous versions remain available.'),
        actions(source, button('Return to saved preferences', () => { pending = null; home(true); }, true)));
      show(nodes, returnRevision === saved.id ? source : focus ? name : undefined, preserve);
      return;
    }
    if (saved.state === 'withdrawn') nodes.push(make('p', 'Confirming a new direction will save it for this applicant. The withdrawn version stays in history.'));
    const comparison = button('Review against saved direction', () => {
      const latest = state?.current;
      if (!latest || !pending) return;
      proposal = { action: intent.action === 'withdraw' ? 'withdraw' : 'revise', base: latest.id,
        text: intent.action === 'withdraw' ? latest.text : intent.text,
        languages: [...(intent.action === 'withdraw' ? latest.languages : intent.languages)] };
      opened = latest.state === 'current' ? { text: latest.text, languages: latest.languages } : { text: '', languages: [] };
      pending = null; review();
    }, true);
    comparison.setAttribute('aria-describedby', context.id + ' ' + description.id);
    nodes.push(actions(comparison, source));
    show(nodes, returnRevision === saved.id ? source : focus ? comparison : undefined, preserve);
  }
  async function openSource(ref: DirectionReference, control: HTMLButtonElement, returnTo: SourceReturn) {
    if (!visit || busy) return;
    const currentVisit = visit, ticket = ++serial;
    const returnStatus = confirmed ? confirmedStatus(confirmed.action, confirmed.checked)
      : pending?.action === 'withdraw' && state?.current?.state === 'withdrawn' ? withdrawnConflict : '';
    const owns = markBusy(control, 'Reading the original direction…');
    let response: Awaited<ReturnType<typeof adapter.source>> | undefined;
    try { response = await adapter.source(currentVisit, ref.id); } catch { /* The current view remains available. */ }
    if (!alive || serial !== ticket || visit !== currentVisit) return;
    busy = false;
    const owned = owns(), preserve = preservePassage(owned);
    if (response?.kind === 'unavailable' && response.visit === currentVisit) { unavailable(); return; }
    if (!response || response.kind !== 'available' || response.visit !== currentVisit || !sameRevision(ref, response.revision)) {
      status.textContent = 'The original direction could not be confirmed.'; returnTo(owned, preserve, owned ? ref.id : undefined); return;
    }
    const name = title('Original direction');
    clearStatus();
    show([name, snapshotCard(response.revision, response.revision.state === 'withdrawn' ? 'Withdrawn direction' : 'Entered by you'),
      actions(button('Back to writing preferences', () => { status.textContent = returnStatus; returnTo(false, false, ref.id); }))], owned ? name : undefined, preserve);
  }
  async function load() {
    status.textContent = 'Checking the current applicant…';
    let value: Awaited<ReturnType<typeof adapter.open>> | undefined;
    try { value = await adapter.open(opening.signal); } catch { /* A missing read is unavailable, never empty. */ }
    if (!alive || opening.signal.aborted) { if (value?.kind === 'available') adapter.retire(value.visit); return; }
    if (value?.kind !== 'available') {
      if (value && value.kind !== 'unavailable') withoutStorage(value.kind, false); else unavailable();
      return;
    }
    visit = value.visit; state = value.snapshot; pending = state.pending;
    applicant = value.applicantLabel;
    context.textContent = 'Applicant · ' + applicant;
    clearStatus(); home();
    giveBack(false);
  }
  void load();
  return { dispose };
};
