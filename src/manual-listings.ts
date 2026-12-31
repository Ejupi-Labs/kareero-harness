import type { CvDraftWorkspace } from './campaign-cv-draft';
import { holdTypedForm } from './unsaved-wording-departure';
import { createAssessmentAdapter } from './local-assessments';
import { mountVacancyAssessment } from './vacancy-assessment';
import { mountEnteredApplication, preventRepeatedPacketOpen, type ApplicationProfile, type RegisterGoalPacket } from './application-packet';
import { focusWorkspaceControl } from './workspace-focus';
import { savedGroup, displayTime, savedSourceReads } from './saved-opportunities';
import { newGoalId, type GoalAdapter, type GoalSummary } from './local-goals';
import { listingDecision, listingGoalChoice, type ListingFocus, type ManualResult } from './listing-decision';
import {
  isManualListing, isPendingListingAction, reviewListing, sameListingInput, sameManualObservation,
  type ListingDraft, type ListingFields, type ManualListing, type ManualListings, type PendingListingAction,
} from './local-manual-listings';

const recoveryKey = 'kareero.manual-listing.pending';
const blankDraft = (): ListingDraft => ({ title: '', url: '', employer: '', excerpt: '' });

function node<K extends keyof HTMLElementTagNameMap>(doc: Document, tag: K, text?: string) {
  const element = doc.createElement(tag);
  if (text !== undefined) element.textContent = text;
  return element;
}

function button(doc: Document, label: string, fn: (event: MouseEvent) => void, primary = false) {
  const element = node(doc, 'button', label);
  element.type = 'button';
  element.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
  element.onclick = event => { if (element.isConnected) fn(event); };
  return element;
}

function enteredDetails(doc: Document, values: HTMLDListElement, time: string) {
  const stamp = node(doc, 'time', displayTime.format(new Date(time)) + ' UTC');
  stamp.dateTime = time;
  const detail = node(doc, 'dd');
  detail.append(stamp);
  values.prepend(node(doc, 'dt', 'Entry method'), node(doc, 'dd', 'Entered manually'),
    node(doc, 'dt', 'Entered in Kareero'), detail);
}

function evidence(doc: Document, item: ListingFields, time?: string, goalTitle?: string) {
  const article = node(doc, 'article');
  article.className = 'detail-body manual-listing-evidence';
  if (goalTitle === undefined) article.append(node(doc, 'h3', item.title));
  const values = node(doc, 'dl');
  values.className = 'vacancy-facts';
  values.append(node(doc, 'dt', 'Original posting'), node(doc, 'dd', item.url),
    node(doc, 'dt', 'Employer'), node(doc, 'dd', item.employer ?? (goalTitle === undefined ? 'Unknown' : 'Employer not entered.')),
    node(doc, 'dt', 'Excerpt'), node(doc, 'dd', item.excerpt ?? 'No excerpt entered.'));
  if (time) enteredDetails(doc, values, time);
  if (goalTitle !== undefined) values.prepend(node(doc, 'dt', 'Goal'), node(doc, 'dd', goalTitle),
    node(doc, 'dt', 'Source status'), node(doc, 'dd', 'Source unverified'));
  article.append(values);
  return article;
}

export { evidence as manualListingEvidence };

export function mountManualListings(
  host: HTMLElement, api: ManualListings, goals: Pick<GoalAdapter, 'listSavedGoals'>,
  back: () => void, origin: GoalSummary | null, makeId = newGoalId,
  workspace?: Pick<CvDraftWorkspace, 'holdLeave'>,
) {
  const doc = host.ownerDocument;
  const leave = button(doc, origin ? 'Back to goal' : 'Back to Today', () => unsaved.requestLeave(back));
  const screen = listingDecision(host, 'manual-listings', leave);
  const { heading, status } = screen;
  const unsaved = holdTypedForm({
    host, panel: screen.content.parentElement!, identity: 'manual-listing', workspace,
    unsaved: () => Object.values(draft).some(value => value !== '') && !recorded(),
    typed: () => draft,
    // Only a button which returns to editing, never one which saves.
    fallback: () => screen.content.parentElement!.querySelector<HTMLElement>('[data-return-to-edits]') ?? heading,
  });
  let live = true;
  let revision = 0;
  let initial = true;
  let draft = blankDraft();
  let draftSave: PendingListingAction | undefined;
  let destination: { id: string; label: string; listing: ManualListing } | undefined;

  function current(token: number) { return live && revision === token; }

  /** A save retained on this device for checking covers the entries it was made from. */
  function recorded() {
    const checked = reviewListing(draft);
    if ('field' in checked) return false;
    try {
      const action = stored()?.action;
      return action?.kind === 'save'
        && JSON.stringify({ listingId: action.input.listingId, ...checked.fields }) === JSON.stringify(action.input);
    } catch { return false; }
  }

  function observation(fields: ListingFields, entered?: string) {
    let article = evidence(doc, fields);
    article.querySelector('h3')!.textContent = 'Listing details';
    if (entered) {
      // A confirmed Save adds the entry time to the existing reviewed text.
      const current = screen.content.firstElementChild;
      if (current instanceof HTMLElement && current.isEqualNode(article)) article = current;
      enteredDetails(doc, article.querySelector('dl')!, entered);
    }
    const source = [fields.employer, 'Entered manually'].filter(Boolean).join(' · ');
    return { title: fields.title, source, evidence: article };
  }

  function page(title: string, message: string, item: ReturnType<typeof observation>, ...controls: HTMLButtonElement[]) {
    screen.show(title, message, { item, controls });
  }

  function returnToEdits(label: string) {
    const control = screen.action(label, edit);
    control.dataset.returnToEdits = '';
    return control;
  }

  function heldDraft() {
    return draftSave ? [returnToEdits('Resume listing draft')] : [];
  }

  function stored() {
    const raw = doc.defaultView?.localStorage.getItem(recoveryKey);
    if (raw === null) return null;
    if (typeof raw !== 'string') throw new Error('Recovery unavailable');
    const value: unknown = JSON.parse(raw);
    if (isPendingListingAction(value)) return { action: value, raw, refused: false };
    if (value && typeof value === 'object' && Object.keys(value).length === 2
      && 'kind' in value && value.kind === 'refused-link' && 'action' in value
      && isPendingListingAction(value.action) && value.action.kind === 'link')
      return { action: value.action, raw, refused: true };
    throw new Error('Recovery unreadable');
  }
  function remember(action: PendingListingAction, retry?: string) {
    const raw = JSON.stringify(action);
    const previous = stored();
    if (retry !== undefined) {
      if (previous?.raw !== retry || retry !== raw) throw new Error('Recovery changed');
      return { raw, firstDispatch: false };
    }
    if (previous) throw new Error('A recorded action needs checking');
    doc.defaultView!.localStorage.setItem(recoveryKey, raw);
    if (stored()?.raw !== raw) throw new Error('Recovery not saved');
    return { raw, firstDispatch: true };
  }
  function forget(raw: string) {
    if (stored()?.raw !== raw) throw new Error('Recovery changed');
    doc.defaultView!.localStorage.removeItem(recoveryKey);
    if (stored() !== null) throw new Error('Recovery still pending');
  }
  function rememberRefusal(action: Extract<PendingListingAction, { kind: 'link' }>, raw: string) {
    if (stored()?.raw !== raw) throw new Error('Recovery changed');
    const refused = JSON.stringify({ kind: 'refused-link', action });
    doc.defaultView!.localStorage.setItem(recoveryKey, refused);
    if (stored()?.raw !== refused) throw new Error('Recovery not saved');
    return refused;
  }
  function itemId(action: PendingListingAction) {
    return action.kind === 'save' ? action.input.listingId : action.listing.listingId;
  }
  function completes(action: PendingListingAction, item: ManualListing) {
    return action.kind === 'save' ? sameListingInput(item, action.input)
      : sameManualObservation(item, action.listing) && item.goalId === action.goalId;
  }
  function actionEvidence(action: PendingListingAction) {
    return action.kind === 'save' ? observation(action.input) : observation(action.listing, action.listing.enteredAt);
  }
  function present(focus?: ListingFocus): ManualResult {
    return (title, message, view, next) => {
      screen.show(title, message, view);
      focus?.(next);
    };
  }

  function result(action: PendingListingAction, item: ManualListing, raw: string, finish: ManualResult, checked = false) {
    if (!isManualListing(item) || !completes(action, item)) throw new Error('Unconfirmed action');
    forget(raw);
    if (draftSave && itemId(draftSave) === itemId(action) && action.kind === 'save'
      && completes(draftSave, item)) {
      draft = blankDraft();
      draftSave = undefined;
    }
    if (action.kind === 'save') showSaved(item, finish);
    else showLinked(item, checked ? 'check' : 'link', finish);
  }

  function target(goalId: string, listing: ManualListing) {
    if (destination?.id === goalId && sameManualObservation(destination.listing, listing)) return destination.label;
    return origin?.id === goalId ? origin.title : undefined;
  }

  function showLinked(item: ManualListing, source: 'save' | 'link' | 'check', finish: ManualResult) {
    const returns = origin?.id === item.goalId;
    const done = returns ? leave : screen.action('Back to Listings', home, true);
    const goal = item.goalId && target(item.goalId, item);
    const reference = goal ? ' Goal · ' + goal : ' Goal reference · ' + item.goalId;
    const linked = goal ? 'Linked to ' + goal + ' on this device.' : 'The listing was linked to the selected goal.' + reference;
    const message = source === 'save'
      ? 'The original save is confirmed. This listing is already linked to a saved goal.' + reference
      : source === 'check' ? 'Check confirmed. ' + linked : linked;
    finish(source === 'save' ? 'Listing saved' : 'Listing linked', message, {
      verifiedAssignment: true,
      item: observation(item, item.enteredAt), controls: returns ? heldDraft() : [done, ...heldDraft()],
      exit: returns ? { label: 'Return to this goal', primary: true } : undefined,
    }, done);
  }

  function localRecovery(action: PendingListingAction, retryRaw: string | undefined, problem: string) {
    const intent = action.kind === 'save' ? 'will save this listing' :
      'will link this listing to ' + (target(action.goalId, action.listing) ?? 'the chosen goal');
    const consequence = retryRaw === undefined
      ? 'If nothing is pending and recovery works, checking ' + intent + '. A recorded action takes priority.'
      : 'Check the recorded action before trying again. A missing record cannot start another request.' + chosenDestination(action);
    const retry = screen.action('Check local recovery', () => {
      let entry;
      try { entry = stored(); }
      catch { localRecovery(action, retryRaw, 'Local recovery is still unavailable.'); return; }
      if (entry) {
        recover(entry.action, entry.raw, 'Check the recorded action before continuing.', screen.beginManualDecision());
      } else if (retryRaw === undefined) void dispatch(action);
      else localRecovery(action, retryRaw, 'The original recovery record could not be found.');
    }, true);
    const finish = screen.beginManualDecision();
    finish('Listing needs attention', problem + ' No new request was sent. ' + consequence,
      { item: actionEvidence(action), controls: [retry] }, retry);
  }

  async function dispatch(action: PendingListingAction, retryRaw?: string) {
    const token = ++revision;
    let raw: string;
    let firstDispatch: boolean;
    try { ({ raw, firstDispatch } = remember(action, retryRaw)); }
    catch { localRecovery(action, retryRaw, 'Kareero could not verify local recovery.'); return; }
    const finish = screen.beginManualDecision({
      label: action.kind === 'save' ? 'Saving listing' : 'Linking listing',
      message: 'Checking local records…' + chosenDestination(action), item: actionEvidence(action),
    });
    let item: ManualListing;
    try {
      item = action.kind === 'save' ? await api.save(action.input) : await api.link(action.listing, action.goalId);
    } catch (error) {
      // A remounted view may already have checked and retried this exact action.
      // The previous view no longer owns its recovery record, even if the bytes match.
      if (!current(token)) return;
      let refused = false;
      // An exact first refusal settles only this invocation. An older unresolved
      // write would still be possible if this had been a retry.
      if (firstDispatch && action.kind === 'link' && error === 'not_found') {
        try { raw = rememberRefusal(action, raw); refused = true; } catch { /* Leave recovery in place. */ }
      }
      recover(action, raw, refused
        ? 'The link was refused. Check the listing before choosing another goal.'
        : 'Kareero could not confirm this action. Check the same listing.', finish);
      return;
    }
    if (!current(token)) return;
    try { result(action, item, raw, finish); }
    catch { recover(action, raw, 'The saved record could not be confirmed here. Check the same listing.', finish); }
  }
  function chosenDestination(action: PendingListingAction) {
    if (action.kind !== 'link') return '';
    const label = target(action.goalId, action.listing);
    return label ? ' Destination · ' + label : ' Goal reference · ' + action.goalId;
  }

  function recover(action: PendingListingAction, raw: string, message: string, finish = present()) {
    const inspect = screen.action(action.kind === 'save' ? 'Check this save' : 'Check this link', () => void check(action, raw), true);
    finish('Check a listing action', message + chosenDestination(action), {
      item: actionEvidence(action), controls: [inspect],
    }, inspect);
  }
  async function check(action: PendingListingAction, raw: string) {
    const token = ++revision;
    const finish = screen.beginManualDecision({
      label: 'Check a listing action', message: 'Checking the original local record…' + chosenDestination(action),
      item: actionEvidence(action),
    });
    function currentRecord() {
      const entry = stored();
      if (entry?.raw === raw) return entry;
      if (entry) {
        recover(entry.action, entry.raw, 'Local recovery changed. Check the recorded action shown here.', finish);
      } else {
        finish('Check a listing action',
          'The original recovery record is missing. This action is still unconfirmed.' + chosenDestination(action),
          { item: actionEvidence(action) }, leave);
      }
      return null;
    }
    try {
      const entry = currentRecord();
      if (!entry) return;
      const item = await api.check(itemId(action));
      if (!current(token) || !currentRecord()) return;
      if (item && !isManualListing(item)) throw new Error('Unrecognized listing');
      if (item && completes(action, item)) {
        result(action, item, raw, finish, true);
        return;
      }
      const safeRetry = action.kind === 'save' ? item === null
        : !!item && item.goalId === null && sameManualObservation(item, action.listing);
      if (entry.refused && action.kind === 'link' && item && safeRetry) {
        const choose = screen.action('Choose another goal', () => {
          try { forget(raw); goalPicker(item, action.goalId); }
          catch { status.textContent = 'Local recovery could not be updated.'; }
        }, true);
        finish('Listing is still unassigned',
          'The previous link was refused. You can choose a different saved goal.' + chosenDestination(action),
          { item: observation(item, item.enteredAt), controls: [choose] }, choose);
        return;
      }
      if (safeRetry) {
        const retry = screen.action(action.kind === 'save' ? 'Retry the same save' : 'Retry the same link',
          () => void dispatch(action, raw), true);
        const message = action.kind === 'link'
          ? 'This listing is still unassigned. You can retry the same link.' + chosenDestination(action)
          : 'No matching record was found on this check. You can retry the same save.';
        finish('Check a listing action', message, { item: actionEvidence(action), controls: [retry] }, retry);
        return;
      }
      if (item) {
        const dismiss = screen.action('Return to Listings', () => {
          try {
            forget(raw);
            home();
          } catch { status.textContent = 'Local recovery could not be updated.'; }
        }, true);
        finish('Listing action conflicts',
          'The saved record conflicts with this action. It was not changed.' + chosenDestination(action),
          { item: actionEvidence(action), controls: [dismiss] }, dismiss);
      } else {
        recover(action, raw, 'The original listing could not be found. Try checking again.', finish);
      }
    } catch {
      if (current(token)) recover(action, raw, 'The original record could not be checked. Try checking again.', finish);
    }
  }
  function showSaved(item: ManualListing, finish: ManualResult) {
    if (item.goalId !== null) { showLinked(item, 'save', finish); return; }
    const choose = screen.action('Choose a saved goal', () => goalPicker(item), true);
    finish('Listing saved', 'This listing is saved without a goal.', {
      verifiedAssignment: true,
      item: observation(item, item.enteredAt), controls: [choose, ...heldDraft()], exit: { label: 'Review later' },
    }, choose);
  }

  function goalPicker(item: ManualListing, excludeGoal: string | null = null, focus = screen.afterAction(true)) {
    const chooser = listingGoalChoice({
      kind: 'manual', goals, screen, suggest: origin?.id, exclude: excludeGoal,
      onLink(goal, label) {
        if (!live) return;
        destination = { id: goal.id, label, listing: item };
        void dispatch({ kind: 'link', listing: item, goalId: goal.id });
      },
    });
    const cancel = screen.action('Back to listing', () => {
      ++revision;
      showSaved(item, present(screen.focus));
    });
    screen.show('Choose a saved goal', '', {
      item: observation(item, item.enteredAt), controls: [...chooser.controls, cancel],
    });
    void chooser.load(focus);
  }

  function edit() {
    ++revision;
    draftSave = undefined;
    destination = undefined;
    function cancel() {
      unsaved.requestLeave(() => {
        draft = blankDraft();
        home();
      });
    }
    const form = node(doc, 'form');
    form.noValidate = true;
    const inputs = new Map<keyof ListingDraft, HTMLInputElement | HTMLTextAreaElement>();
    for (const [name, text, note] of [
      ['title', 'Listing title', 'One line, up to 200 characters.'],
      ['url', 'Original posting URL', 'Use the full HTTP or HTTPS address, up to 2,048 characters.'],
      ['employer', 'Employer (optional)', 'One line, up to 200 characters.'],
      ['excerpt', 'Excerpt (optional)', 'Up to 4,000 characters.'],
    ] as const) {
      const field = node(doc, 'div');
      field.className = 'field';
      field.dataset.focusContext = '';
      const label = node(doc, 'label', text);
      const input = name === 'excerpt' || name === 'url' ? node(doc, 'textarea') : node(doc, 'input');
      input.id = 'manual-listing-' + name;
      label.htmlFor = input.id;
      const hint = node(doc, 'p', note);
      hint.id = input.id + '-hint';
      hint.className = 'hint';
      input.setAttribute('aria-describedby', hint.id);
      input.value = draft[name];
      if (name === 'url' && input instanceof HTMLTextAreaElement) {
        input.inputMode = 'url';
        input.rows = 2;
        input.spellcheck = false;
      }
      if (name === 'title' || name === 'url') input.required = true;
      input.oninput = () => {
        draft[name] = input.value;
        if (input.hasAttribute('aria-invalid')) status.textContent = '';
        input.removeAttribute('aria-invalid');
        input.setAttribute('aria-describedby', hint.id);
      };
      inputs.set(name, input);
      field.append(label, hint, input);
      form.append(field);
    }
    const review = node(doc, 'button', 'Review listing');
    review.type = 'submit';
    review.className = 'button button-primary';
    form.onsubmit = event => {
      event.preventDefault();
      for (const [name, input] of inputs) {
        draft[name] = input.value;
        input.removeAttribute('aria-invalid');
        input.setAttribute('aria-describedby', input.id + '-hint');
      }
      const checked = reviewListing(draft);
      if ('field' in checked) {
        status.id = 'manual-listing-validation';
        status.textContent = checked.message;
        const input = inputs.get(checked.field)!;
        input.setAttribute('aria-invalid', 'true');
        input.setAttribute('aria-describedby', input.id + '-hint ' + status.id);
        screen.focus(input);
        return;
      }
      page('Review listing', 'Review the text that will be saved on this device.', observation(checked.fields),
        screen.action('Save listing', () => {
          let listingId: string;
          try { listingId = makeId(); } catch { status.textContent = 'A listing identity could not be created.'; return; }
          const action: PendingListingAction = { kind: 'save', input: { listingId, ...checked.fields } };
          if (!isPendingListingAction(action)) { status.textContent = 'A listing identity could not be created.'; return; }
          draftSave = action;
          void dispatch(action);
        }, true), returnToEdits('Back to editing'), screen.action('Cancel import', cancel));
      screen.focus(heading);
    };
    const actions = node(doc, 'div');
    actions.className = 'actions';
    actions.dataset.focusContext = '';
    actions.append(review, button(doc, 'Cancel import', cancel), leave);
    form.append(actions);
    screen.show('Add listing manually', 'Paste or type the text from the original posting.', { content: [form], exit: false });
    screen.focus(inputs.get('title')!);
  }
  function home() {
    let token = ++revision;
    const openEditor = initial && origin;
    initial = false;
    try {
      const waiting = stored();
      if (waiting) { recover(waiting.action, waiting.raw, 'A previous listing action needs checking.'); screen.focus(heading); return; }
    } catch {
      screen.show('Listings', 'Local recovery could not be read.', { controls: [screen.action('Try reading again', home, true)] });
      screen.focus(heading);
      return;
    }
    if (openEditor) { edit(); return; }
    const start = heldDraft()[0] ?? screen.action('Add listing manually', edit, true);
    const unassigned = node(doc, 'h2', 'Unassigned listings');
    const list = node(doc, 'div');
    const choices = new Map<string, { item: ManualListing; choose: HTMLButtonElement; label: string }>();
    const unavailable = '[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled';
    list.className = 'unassigned-listings';
    screen.show('Listings', 'Checking saved listings…', {
      controls: [start], content: [unassigned, list],
    });
    screen.focus(heading);
    let pageAction: { button: HTMLButtonElement; label: string } | undefined;
    function appendPageAction(label: string, after: string | null) {
      const control = button(doc, label, () => void load(after, control));
      pageAction = { button: control, label };
      list.append(control);
      return control;
    }
    void load(null);
    async function load(after: string | null, action?: HTMLButtonElement) {
      if (!current(token) || list.parentElement !== screen.content) return;
      if (action) {
        if (action.closest(unavailable) || action.parentElement !== list || action.textContent !== pageAction?.label
          || action !== pageAction?.button) return;
        pageAction = undefined;
        token = ++revision;
        action.setAttribute('aria-disabled', 'true');
        screen.report('Checking more saved listings…');
      }
      const owner = token;
      const show = screen.afterRead(action);
      let next: HTMLButtonElement | undefined;
      try {
        const result = await api.list(null, after);
        if (!current(owner)) return;
        if (result.listings.some(item => choices.has(item.listingId) || item.goalId !== null || !isManualListing(item))
          || (after && !result.listings.length)) throw new Error('Invalid unassigned page');
        for (const item of result.listings) {
          const entry = evidence(doc, item, item.enteredAt);
          const identity = node(doc, 'div');
          const title = entry.querySelector('h3')!;
          const choose = button(doc, '', event => {
            const choice = choices.get(item.listingId);
            if (!current(token) || list.parentElement !== screen.content || entry.parentElement !== list
              || identity.parentElement !== entry || title.parentElement !== identity || title.textContent !== item.title
              || choose.parentElement !== identity || choice?.choose !== choose || choice.label !== choose.textContent
              || choose.closest(unavailable)) return;
            // A native click need not move focus in WebKit. A retired control
            // cannot take over from a different focused action.
            const active = doc.activeElement;
            if (!event.isTrusted && active !== choose && active !== heading && active !== doc.body) return;
            ++revision;
            goalPicker(item, null, screen.afterRowChoice());
          });
          choices.set(item.listingId, { item, choose, label: '' });
          next ??= choose;
          identity.dataset.focusContext = '';
          identity.append(title, choose);
          entry.prepend(identity);
          list.append(entry);
        }
        const suffixCounts = new Map<string, number>();
        for (const id of choices.keys()) {
          const suffix = id.slice(-8);
          suffixCounts.set(suffix, (suffixCounts.get(suffix) ?? 0) + 1);
        }
        for (const [id, choice] of choices) {
          const { item, choose } = choice;
          const suffix = id.slice(-8);
          const reference = suffixCounts.get(suffix) === 1 ? suffix : id;
          const label = `Choose a goal for ${item.title} · Listing ${reference}`;
          choice.label = label;
          if (choose.textContent !== label) choose.textContent = label;
        }
        next ??= start;
        screen.report(!choices.size ? 'No unassigned listings.' : choices.size === 1
          ? 'One unassigned listing shown.' : choices.size + ' unassigned listings shown.');
        if (result.nextAfterListingId) {
          appendPageAction('Load more unassigned listings', result.nextAfterListingId);
        }
      } catch {
        if (current(owner)) {
          screen.report('Unassigned listings could not be read.');
          next = appendPageAction('Try reading listings again', after);
        }
      } finally {
        if (current(owner) && action && next) {
          const successor = next;
          show(() => { action.remove(); return successor; });
        }
      }
    }
  }
  home();
  return { dispose() { live = false; revision++; unsaved.dispose(); screen.dispose(); } };
}

export function mountGoalManualListings(
  host: HTMLElement, goalId: string, api: ManualListings, open: () => void, entry: HTMLElement = host, goalTitle?: string,
  profile?: ApplicationProfile,
  registerPacket?: RegisterGoalPacket,
) {
  const doc = host.ownerDocument;
  const { group, toggle, body, report, setExpanded } = savedGroup(doc, 'Entered manually');
  const reads = savedSourceReads(group);
  const list = node(doc, 'div');
  const controls = node(doc, 'div');
  controls.className = 'saved-pagination';
  body.append(list, controls);
  host.replaceChildren(group);
  const add = button(doc, 'Add listing manually', open);
  add.dataset.focus = 'add-listing';
  entry.append(add);
  const seen = new Set<string>();
  let live = true;
  let busy = false;
  let preparation: { dispose(): void; interruptGoalDeparture(): void } | null = null;
  toggle.addEventListener('click', () => { if (body.hidden) preparation?.interruptGoalDeparture(); });

  function prepare(item: ManualListing, action: HTMLButtonElement, kind: 'assessment' | 'packet') {
    if (!live || busy || preparation || !group.isConnected || body.hidden || !list.contains(action) ||
      item.goalId !== goalId || !seen.has(item.listingId)) return;
    const editor = node(doc, kind === 'packet' ? 'div' : 'section');
    editor.className = 'vacancy-search';
    let mounted: { dispose(): void; interruptGoalDeparture?(): void } | undefined;
    const visit = { dispose: () => mounted?.dispose(), interruptGoalDeparture: () => mounted?.interruptGoalDeparture?.() };
    preparation = visit;
    list.hidden = controls.hidden = true;
    body.append(editor);
    const scope = { goalId, vacancyId: 'manual:' + item.listingId };
    const expected = { listing: item, goalTitle };
    const back = () => {
      if (!live || preparation !== visit || !body.contains(editor)) return;
      visit.dispose();
      preparation = null;
      editor.remove();
      list.hidden = controls.hidden = false;
      if (body.hidden) focusWorkspaceControl(toggle);
      else focusWorkspaceControl(action);
    };
    const instance = kind === 'assessment'
      ? mountVacancyAssessment(editor, scope, back, createAssessmentAdapter(undefined, expected),
        registerPacket && { register: registerPacket, reveal: () => setExpanded(true) })
      : mountEnteredApplication(editor, scope, back, expected, profile,
        registerPacket && { register: registerPacket, reveal: () => setExpanded(true) });
    if (live && preparation === visit) mounted = instance;
    else instance.dispose();
  }

  function record(item: ManualListing) {
    const row = node(doc, 'div');
    const article = evidence(doc, item, item.enteredAt);
    const details = article.querySelector('dl')!;
    details.className = 'manual-saved-facts';
    details.prepend(node(doc, 'dt', 'Listing ID'), node(doc, 'dd', item.listingId));
    details.append(node(doc, 'dt', 'Source status'), node(doc, 'dd', 'Source unverified'));
    for (const caption of details.querySelectorAll(':scope > dt')) {
      caption.setAttribute('aria-label', caption.textContent);
    }
    for (const value of details.querySelectorAll(':scope > dd')) {
      const text = value.textContent;
      if (!value.childElementCount && text && !/[\t\r\n\p{Zl}\p{Zp}]/u.test(text) && [...text].length <= 200) {
        value.setAttribute('aria-label', text);
      }
    }
    const actions = node(doc, 'div');
    actions.className = 'actions saved-actions';
    for (const [label, kind] of [
      ['Assess for this goal', 'assessment'], ['Prepare application packet', 'packet'],
    ] as const) {
      const action = button(doc, label, () => prepare(item, action, kind));
      if (kind === 'packet') action.addEventListener('keydown', preventRepeatedPacketOpen);
      action.setAttribute('aria-label', label + ' for ' + item.title + ', entered manually, listing ' + item.listingId);
      actions.append(action);
    }
    row.append(article, actions);
    return row;
  }

  function pageAction(label: string, after: string | null) {
    const action = button(doc, label, () => {
      if (group.isConnected && !body.hidden && controls.contains(action)) void load(after, action);
    });
    controls.replaceChildren(action);
    return action;
  }

  async function load(after: string | null, owner?: HTMLButtonElement) {
    if (!live || busy) return;
    busy = true;
    const read = reads.begin(owner);
    owner?.setAttribute('aria-disabled', 'true');
    const loaded = seen.size ? `${seen.size} loaded · ` : '';
    read.update(() => report(loaded + 'Checking linked listings…', 'checking'));
    let target: HTMLElement = toggle;
    try {
      const { listings, nextAfterListingId: next } = await api.list(goalId, after);
      if (!live) return;
      if (!listings.every(item => isManualListing(item) && item.goalId === goalId && !seen.has(item.listingId))
          || new Set(listings.map(item => item.listingId)).size !== listings.length
          || (next !== null && next !== listings.at(-1)?.listingId)) throw new Error('Inconsistent manual listing page');
      const records = listings.map(record);
      for (const item of listings) seen.add(item.listingId);
      read.update(() => {
        list.append(...records);
        controls.replaceChildren();
        if (next) pageAction('Load more linked listings', next);
        report(next ? `${seen.size} loaded` : seen.size ? `${seen.size} linked` : 'No manually entered listings linked to this goal.');
        if (!seen.size && !next) {
          // The summary owns the status. The settled body contains only static guidance.
          body.removeAttribute('aria-busy');
          body.replaceChildren('Add a listing manually, then choose this goal to link it.');
        }
        const title = records[0]?.querySelector('h3');
        if (title) { title.tabIndex = -1; target = title; }
      });
    } catch {
      if (!live) return;
      read.update(() => {
        report(loaded + (seen.size ? 'Next page unavailable' : 'Linked listings unavailable'), 'failed');
        target = pageAction('Try reading linked listings again', after);
      });
    } finally {
      busy = false;
      read.finish(live ? (body.hidden ? toggle : target) : undefined);
    }
  }

  void load(null);
  return { setExpanded, dispose() { live = false; preparation?.dispose(); reads.dispose(); } };
}
