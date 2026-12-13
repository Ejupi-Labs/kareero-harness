import { savedGroup, displayTime, savedSourceReads } from './saved-opportunities';
import { newGoalId, type GoalAdapter, type GoalSummary } from './local-goals';
import { listingDecision, listingGoalChoice, type ListingFocus } from './listing-decision';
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
) {
  const doc = host.ownerDocument;
  const leave = button(doc, origin ? 'Back to goal' : 'Back to Today', back);
  const screen = listingDecision(host, 'manual-listings', leave);
  const { heading, status } = screen;
  let live = true;
  let revision = 0;
  let initial = true;
  let draft = blankDraft();
  let draftSave: PendingListingAction | undefined;
  let destination: { id: string; label: string } | undefined;

  function current(token: number) { return live && revision === token; }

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

  function heldDraft() {
    return draftSave ? [button(doc, 'Resume listing draft', edit)] : [];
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
  function result(action: PendingListingAction, item: ManualListing, raw: string, focus: ListingFocus) {
    if (!isManualListing(item) || !completes(action, item)) throw new Error('Unconfirmed action');
    forget(raw);
    if (draftSave && itemId(draftSave) === itemId(action) && action.kind === 'save'
      && completes(draftSave, item)) {
      draft = blankDraft();
      draftSave = undefined;
    }
    if (action.kind === 'save') showSaved(item, focus);
    else showLinked(item, false, focus);
  }

  function target(goalId: string) {
    return destination?.id === goalId ? destination.label : origin?.id === goalId ? origin.title : undefined;
  }

  function showLinked(item: ManualListing, recoveredSave: boolean, focus?: ListingFocus) {
    const returns = origin?.id === item.goalId;
    const done = returns ? leave : button(doc, 'Back to Listings', home, true);
    const goal = item.goalId && target(item.goalId);
    const reference = goal ? ' Goal · ' + goal : ' Goal reference · ' + item.goalId;
    const message = recoveredSave
      ? 'The original save is confirmed. This listing is already linked to a saved goal.' + reference
      : goal ? 'Linked to ' + goal + ' on this device.' : 'The listing was linked to the selected goal.' + reference;
    screen.show(recoveredSave ? 'Listing saved' : 'Listing linked', message, {
      item: observation(item, item.enteredAt), controls: returns ? heldDraft() : [done, ...heldDraft()],
      exit: returns ? { label: 'Return to this goal', primary: true } : undefined,
    });
    focus?.(done);
  }

  async function dispatch(action: PendingListingAction, retryRaw?: string) {
    const focus = screen.afterAction(true);
    const token = ++revision;
    let raw: string;
    let firstDispatch: boolean;
    try { ({ raw, firstDispatch } = remember(action, retryRaw)); }
    catch {
      const intent = action.kind === 'save' ? 'will save this listing' :
        'will link this listing to ' + (target(action.goalId) ?? 'the chosen goal');
      const consequence = retryRaw === undefined
        ? 'If nothing is pending and recovery works, checking ' + intent + '. A recorded action takes priority.'
        : 'Check the recorded action before trying again. A missing record cannot start another request.';
      const retry = button(doc, 'Check local recovery', () => {
        try {
          const entry = stored();
          if (entry) recover(entry.action, entry.raw, 'Check the recorded action before continuing.', screen.afterAction(true));
          else if (retryRaw === undefined) void dispatch(action);
          else screen.report('The original recovery record could not be found. ' + consequence);
        } catch { screen.report('Local recovery is still unavailable. ' + consequence); }
      }, true);
      page('Listing needs attention', 'Kareero could not verify local recovery. No new request was sent. ' + consequence,
        actionEvidence(action), retry);
      focus(retry);
      return;
    }
    page(action.kind === 'save' ? 'Saving listing' : 'Linking listing', 'Checking local records…', actionEvidence(action));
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
        : 'Kareero could not confirm this action. Check the same listing.', focus);
      return;
    }
    if (!current(token)) return;
    try { result(action, item, raw, focus); }
    catch { recover(action, raw, 'The saved record could not be confirmed here. Check the same listing.', focus); }
  }
  function chosenDestination(action: PendingListingAction) {
    if (action.kind !== 'link') return '';
    const label = target(action.goalId);
    return label ? ' Destination · ' + label : ' Goal reference · ' + action.goalId;
  }

  function recover(action: PendingListingAction, raw: string, message: string, focus?: ListingFocus) {
    const inspect = button(doc, action.kind === 'save' ? 'Check this save' : 'Check this link', () => void check(action, raw), true);
    page('Check a listing action', message + chosenDestination(action), actionEvidence(action), inspect);
    focus?.(inspect);
  }
  async function check(action: PendingListingAction, raw: string) {
    const focus = screen.afterAction(true);
    const token = ++revision;
    page('Check a listing action', 'Checking the original local record…' + chosenDestination(action), actionEvidence(action));
    function currentRecord() {
      const entry = stored();
      if (entry?.raw === raw) return entry;
      if (entry) {
        recover(entry.action, entry.raw, 'Local recovery changed. Check the recorded action shown here.', focus);
      } else {
        page('Check a listing action', 'The original recovery record is missing. This action is still unconfirmed.',
          actionEvidence(action));
        focus(leave);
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
        result(action, item, raw, focus);
        return;
      }
      const safeRetry = action.kind === 'save' ? item === null
        : !!item && item.goalId === null && sameManualObservation(item, action.listing);
      if (entry.refused && action.kind === 'link' && item && safeRetry) {
        const choose = button(doc, 'Choose another goal', () => {
          try { forget(raw); goalPicker(item, action.goalId); }
          catch { status.textContent = 'Local recovery could not be updated.'; }
        }, true);
        page('Listing is still unassigned', 'The previous link was refused. You can choose a different saved goal.',
          observation(item, item.enteredAt), choose);
        focus(choose);
        return;
      }
      if (safeRetry) {
        const retry = button(doc, action.kind === 'save' ? 'Retry the same save' : 'Retry the same link',
          () => void dispatch(action, raw), true);
        const message = action.kind === 'link'
          ? 'This listing is still unassigned. You can retry the same link.' + chosenDestination(action)
          : 'No matching record was found on this check. You can retry the same save.';
        page('Check a listing action', message, actionEvidence(action), retry);
        focus(retry);
        return;
      }
      if (item) {
        const dismiss = button(doc, 'Return to Listings', () => {
          try {
            forget(raw);
            home();
          } catch { status.textContent = 'Local recovery could not be updated.'; }
        }, true);
        page('Listing action conflicts', 'The saved record conflicts with this action. It was not changed.',
          actionEvidence(action), dismiss);
        focus(dismiss);
      } else {
        recover(action, raw, 'The original listing could not be found. Try checking again.', focus);
      }
    } catch {
      if (current(token)) recover(action, raw, 'The original record could not be checked. Try checking again.', focus);
    }
  }
  function showSaved(item: ManualListing, focus?: ListingFocus) {
    if (item.goalId !== null) { showLinked(item, true, focus); return; }
    const choose = button(doc, 'Choose a saved goal', () => goalPicker(item), true);
    screen.show('Listing saved', 'This listing is saved without a goal.', {
      item: observation(item, item.enteredAt), controls: [choose, ...heldDraft()], exit: { label: 'Review later' },
    });
    focus?.(choose);
  }

  function goalPicker(item: ManualListing, excludeGoal: string | null = null, focus = screen.afterAction(true)) {
    const chooser = listingGoalChoice({
      kind: 'manual', goals, screen, suggest: origin?.id, exclude: excludeGoal,
      onLink(goal, label) {
        if (!live) return;
        destination = { id: goal.id, label };
        void dispatch({ kind: 'link', listing: item, goalId: goal.id });
      },
    });
    const cancel = button(doc, 'Back to listing', () => {
      ++revision;
      showSaved(item, screen.focus);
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
      draft = blankDraft();
      home();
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
        button(doc, 'Save listing', () => {
          let listingId: string;
          try { listingId = makeId(); } catch { status.textContent = 'A listing identity could not be created.'; return; }
          const action: PendingListingAction = { kind: 'save', input: { listingId, ...checked.fields } };
          if (!isPendingListingAction(action)) { status.textContent = 'A listing identity could not be created.'; return; }
          draftSave = action;
          void dispatch(action);
        }, true), button(doc, 'Back to editing', edit), button(doc, 'Cancel import', cancel));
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
      screen.show('Listings', 'Local recovery could not be read.', { controls: [button(doc, 'Try reading again', home, true)] });
      screen.focus(heading);
      return;
    }
    if (openEditor) { edit(); return; }
    const start = heldDraft()[0] ?? button(doc, 'Add listing manually', edit, true);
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
  return { dispose() { live = false; revision++; screen.dispose(); } };
}

export function mountGoalManualListings(
  host: HTMLElement, goalId: string, api: ManualListings, open: () => void, entry: HTMLElement = host,
) {
  const doc = host.ownerDocument;
  const { group, summary, body, report } = savedGroup(doc, 'Entered manually');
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

  function pageAction(label: string, after: string | null) {
    const action = button(doc, label, () => {
      if (controls.contains(action)) void load(after, action);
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
    let target: HTMLElement = summary;
    try {
      const { listings, nextAfterListingId: next } = await api.list(goalId, after);
      if (!live) return;
      if (!listings.every(item => isManualListing(item) && item.goalId === goalId && !seen.has(item.listingId))
          || new Set(listings.map(item => item.listingId)).size !== listings.length
          || (next !== null && next !== listings.at(-1)?.listingId)) throw new Error('Inconsistent manual listing page');
      const records = listings.map(item => evidence(doc, item, item.enteredAt));
      for (const item of listings) seen.add(item.listingId);
      read.update(() => {
        list.append(...records);
        controls.replaceChildren();
        if (next) pageAction('Load more linked listings', next);
        report(next ? `${seen.size} loaded` : seen.size ? `${seen.size} linked` : 'No manually entered listings linked to this goal.');
        if (!seen.size) list.append('Add a listing manually, then choose this goal to link it.');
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
      read.finish(live ? (group.open ? target : summary) : undefined);
    }
  }

  void load(null);
  return { dispose() { live = false; reads.dispose(); } };
}
