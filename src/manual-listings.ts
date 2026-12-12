import { savedGroup, displayTime, readReturn } from './saved-opportunities';
import { newGoalId, type GoalAdapter, type GoalSummary } from './local-goals';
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

function button(doc: Document, label: string, fn: () => void, primary = false) {
  const element = node(doc, 'button', label);
  element.type = 'button';
  element.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
  element.onclick = () => { if (element.isConnected) fn(); };
  return element;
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
  if (time) {
    const stamp = node(doc, 'time', displayTime.format(new Date(time)) + ' UTC');
    stamp.dateTime = time;
    const detail = node(doc, 'dd');
    detail.append(stamp);
    values.prepend(node(doc, 'dt', 'Entry method'), node(doc, 'dd', 'Entered manually'),
      node(doc, 'dt', 'Entered in Kareero'), detail);
  }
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
  const heading = node(doc, 'h1', 'Listings');
  heading.tabIndex = -1;
  const status = node(doc, 'p');
  status.setAttribute('role', 'status');
  const body = node(doc, 'section');
  body.className = 'manual-listings';
  const leave = button(doc, origin ? 'Back to goal' : 'Back to Today', back);
  host.replaceChildren(heading, status, body, leave);
  let live = true;
  let revision = 0;
  let focusChanges = 0;
  let draft = blankDraft();
  const countFocus = () => { focusChanges++; };
  doc.addEventListener('focusin', countFocus, true);

  function current(token: number) { return live && revision === token; }
  function focusAfter() {
    const active = doc.activeElement;
    const before = focusChanges;
    return (destination: HTMLElement) => {
      if (live && host.contains(active) && before === focusChanges
        && (doc.activeElement === active || doc.activeElement === doc.body)) destination.focus();
    };
  }
  function focusAfterReplacingAction() {
    if (body.contains(doc.activeElement)) heading.focus();
    return focusAfter();
  }
  function page(title: string, message: string, ...children: Node[]) {
    heading.textContent = title;
    status.textContent = message;
    body.replaceChildren(...children);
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
  function remember(action: PendingListingAction) {
    const raw = JSON.stringify(action);
    const previous = stored();
    if (previous && previous.raw !== raw) throw new Error('A different action needs checking');
    doc.defaultView!.localStorage.setItem(recoveryKey, raw);
    if (stored()?.raw !== raw) throw new Error('Recovery not saved');
    return { raw, firstDispatch: previous === null };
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
    return action.kind === 'save' ? evidence(doc, action.input) : evidence(doc, action.listing, action.listing.enteredAt);
  }
  function result(action: PendingListingAction, item: ManualListing, raw: string, focus: ReturnType<typeof focusAfter>) {
    if (!completes(action, item)) throw new Error('Unconfirmed action');
    forget(raw);
    draft = blankDraft();
    if (action.kind === 'save') showSaved(item, focus);
    else {
      const done = button(doc, origin?.id === item.goalId ? 'Return to this goal' : 'Back to Listings',
        origin?.id === item.goalId ? back : () => home(), true);
      page('Listing linked', 'The listing was linked to the selected goal.', evidence(doc, item, item.enteredAt), done);
      focus(done);
    }
  }
  async function dispatch(action: PendingListingAction) {
    const focus = focusAfterReplacingAction();
    const token = ++revision;
    let raw: string;
    let firstDispatch: boolean;
    try { ({ raw, firstDispatch } = remember(action)); }
    catch {
      const retry = button(doc, 'Check local recovery', () => {
        try {
          const entry = stored();
          if (entry) recover(entry.action, entry.raw, 'Check the recorded action before continuing.', focusAfterReplacingAction());
          else void dispatch(action);
        } catch { status.textContent = 'Local recovery is still unavailable.'; }
      }, true);
      page('Listing needs attention', 'Kareero could not verify local recovery. No new request was sent.', actionEvidence(action), retry);
      focus(retry);
      return;
    }
    page(action.kind === 'save' ? 'Saving listing' : 'Linking listing', 'Checking local records…', actionEvidence(action));
    let item: ManualListing;
    try {
      item = action.kind === 'save' ? await api.save(action.input) : await api.link(action.listing, action.goalId);
    } catch (error) {
      let refused = false;
      // An exact first refusal settles only this invocation. An older unresolved
      // write would still be possible if this had been a retry.
      if (firstDispatch && action.kind === 'link' && error === 'not_found') {
        try { raw = rememberRefusal(action, raw); refused = true; } catch { /* Leave recovery in place. */ }
      }
      if (current(token)) recover(action, raw, refused
        ? 'The link was refused. Check the listing before choosing another goal.'
        : 'Kareero could not confirm this action. Check the same listing.', focus);
      return;
    }
    if (!current(token)) return;
    try { result(action, item, raw, focus); }
    catch { recover(action, raw, 'The saved record could not be confirmed here. Check the same listing.', focus); }
  }
  function recover(action: PendingListingAction, raw: string, message: string, focus?: ReturnType<typeof focusAfter>) {
    const inspect = button(doc, action.kind === 'save' ? 'Check this save' : 'Check this link', () => void check(action, raw), true);
    page('Check a listing action', message, actionEvidence(action), inspect);
    focus?.(inspect);
  }
  async function check(action: PendingListingAction, raw: string) {
    const focus = focusAfterReplacingAction();
    const token = ++revision;
    page('Check a listing action', 'Checking the original local record…', actionEvidence(action));
    try {
      const entry = stored();
      if (entry?.raw !== raw) throw new Error('Recovery changed');
      const item = await api.check(itemId(action));
      if (!current(token)) return;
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
          evidence(doc, item, item.enteredAt), choose);
        focus(choose);
        return;
      }
      if (safeRetry) {
        const retry = button(doc, action.kind === 'save' ? 'Retry the same save' : 'Retry the same link',
          () => void dispatch(action), true);
        page('Check a listing action', 'No matching record was found on this check. You can try the same action again.',
          actionEvidence(action), retry);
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
  function showSaved(item: ManualListing, focus?: ReturnType<typeof focusAfter>) {
    if (item.goalId !== null) {
      const returnsToGoal = origin?.id === item.goalId;
      const done = button(doc, returnsToGoal ? 'Return to this goal' : 'Back to Listings',
        returnsToGoal ? back : home, true);
      page('Listing saved', 'The original save is confirmed. This listing is already linked to a saved goal.',
        evidence(doc, item, item.enteredAt), done);
      focus?.(done);
      return;
    }
    const choose = button(doc, 'Choose a saved goal', () => goalPicker(item), true);
    const later = button(doc, 'Review later', back);
    page('Listing saved', 'This listing is saved without a goal.', evidence(doc, item, item.enteredAt), choose, later);
    focus?.(choose);
  }
  function goalPicker(item: ManualListing, excludeGoal: string | null = null) {
    const selected = node(doc, 'select');
    selected.id = 'manual-listing-goal';
    const prompt = node(doc, 'option', 'Select a saved goal');
    prompt.value = '';
    selected.append(prompt);
    const label = node(doc, 'label', 'Saved goal');
    label.htmlFor = selected.id;
    const field = node(doc, 'div');
    field.className = 'field';
    field.append(label, selected);
    let loaded: GoalSummary[] = [];
    let after: string | null = null;
    const more = button(doc, 'Load more saved goals', () => void load());
    const link = button(doc, 'Link to selected goal', () => {
      if (!loaded.some(goal => goal.id === selected.value)) return;
      void dispatch({ kind: 'link', listing: item, goalId: selected.value });
    }, true);
    link.disabled = true;
    selected.onchange = () => { link.disabled = !selected.value; };
    const cancel = button(doc, 'Back to listing', () => { ++revision; showSaved(item, destination => destination.focus()); });
    page('Choose a saved goal', '', evidence(doc, item, item.enteredAt), field, link, more, cancel);
    heading.focus();
    async function load() {
      const token = ++revision;
      const focus = focusAfter();
      more.disabled = true;
      try {
        const result = await goals.listSavedGoals(after ?? undefined);
        if (!current(token)) return;
        if (!result.ok) throw new Error('Goals unavailable');
        const prior = selected.value;
        loaded = [...loaded, ...result.value.goals
          .filter(goal => goal.id !== excludeGoal && !loaded.some(existing => existing.id === goal.id))];
        after = result.value.nextGoalId;
        selected.replaceChildren(prompt, ...loaded.map((goal, i) => {
          const option = node(doc, 'option', `${goal.title} · ${displayTime.format(new Date(goal.createdAt))} UTC · ${i + 1}`);
          option.value = goal.id;
          return option;
        }));
        selected.value = prior || (origin && loaded.some(goal => goal.id === origin.id) ? origin.id : '');
        link.disabled = !selected.value;
        more.hidden = after === null;
        status.textContent = loaded.length ? '' : after === null
          ? 'No other saved goals are available.' : 'Load more saved goals to continue.';
        focus(selected);
      } catch {
        if (!current(token)) return;
        more.textContent = 'Try reading saved goals again';
        status.textContent = 'Saved goals could not be read.';
      } finally { if (current(token)) more.disabled = false; }
    }
    void load();
  }
  function edit() {
    ++revision;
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
        input.focus();
        return;
      }
      page('Review listing', 'Review the text that will be saved on this device.', evidence(doc, checked.fields),
        button(doc, 'Save listing', () => {
          let listingId: string;
          try { listingId = makeId(); } catch { status.textContent = 'A listing identity could not be created.'; return; }
          const action: PendingListingAction = { kind: 'save', input: { listingId, ...checked.fields } };
          if (!isPendingListingAction(action)) { status.textContent = 'A listing identity could not be created.'; return; }
          void dispatch(action);
        }, true), button(doc, 'Back to editing', edit), button(doc, 'Cancel import', () => { draft = blankDraft(); home(); }));
      heading.focus();
    };
    form.append(review, button(doc, 'Cancel import', () => { draft = blankDraft(); home(); }));
    page('Add listing manually', 'Paste or type the text from the original posting.', form);
    inputs.get('title')?.focus();
  }
  function home() {
    const token = ++revision;
    try {
      const waiting = stored();
      if (waiting) { recover(waiting.action, waiting.raw, 'A previous listing action needs checking.'); heading.focus(); return; }
    } catch {
      page('Listings', 'Local recovery could not be read.', button(doc, 'Try reading again', home, true));
      heading.focus();
      return;
    }
    if (origin && !body.childElementCount) { edit(); return; }
    const start = button(doc, 'Add listing manually', edit, true);
    const unassigned = node(doc, 'h2', 'Unassigned listings');
    const list = node(doc, 'div');
    const choices = new Map<string, { item: ManualListing; choose: HTMLButtonElement }>();
    page('Listings', 'Checking saved listings…', start, unassigned, list);
    heading.focus();
    void load(null, token);
    async function load(after: string | null, owner: number) {
      try {
        const result = await api.list(null, after);
        if (!current(owner)) return;
        status.textContent = result.listings.length || after ? '' : 'No unassigned listings.';
        for (const item of result.listings) {
          if (choices.has(item.listingId)) continue;
          const entry = evidence(doc, item, item.enteredAt);
          const choose = button(doc, '', () => { ++revision; goalPicker(item); });
          choices.set(item.listingId, { item, choose });
          entry.append(choose);
          list.append(entry);
        }
        const suffixCounts = new Map<string, number>();
        for (const id of choices.keys()) {
          const suffix = id.slice(-8);
          suffixCounts.set(suffix, (suffixCounts.get(suffix) ?? 0) + 1);
        }
        for (const [id, { item, choose }] of choices) {
          const suffix = id.slice(-8);
          const reference = suffixCounts.get(suffix) === 1 ? suffix : id;
          choose.textContent = `Choose a goal for ${item.title} · Listing ${reference}`;
        }
        if (result.nextAfterListingId) {
          const more = button(doc, 'Load more unassigned listings', () => {
            more.remove();
            void load(result.nextAfterListingId, ++revision);
          });
          list.append(more);
        }
      } catch {
        if (current(owner)) {
          status.textContent = 'Unassigned listings could not be read.';
          const retry = button(doc, 'Try reading listings again', () => { retry.remove(); void load(after, ++revision); });
          list.append(retry);
        }
      }
    }
  }
  home();
  return { dispose() { live = false; revision++; doc.removeEventListener('focusin', countFocus, true); } };
}

export function mountGoalManualListings(
  host: HTMLElement, goalId: string, api: ManualListings, open: () => void, entry: HTMLElement = host,
) {
  const doc = host.ownerDocument;
  const { group, summary, body, report } = savedGroup(doc, 'Entered manually');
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
    const finish = readReturn(owner);
    owner?.setAttribute('aria-disabled', 'true');
    const loaded = seen.size ? `${seen.size} loaded · ` : '';
    report(loaded + 'Checking linked listings…', 'checking');
    let target: HTMLElement = summary;
    try {
      const { listings, nextAfterListingId: next } = await api.list(goalId, after);
      if (!live) return;
      if (!listings.every(item => isManualListing(item) && item.goalId === goalId && !seen.has(item.listingId))
          || new Set(listings.map(item => item.listingId)).size !== listings.length
          || (next !== null && next !== listings.at(-1)?.listingId)) throw new Error('Inconsistent manual listing page');
      const records = listings.map(item => evidence(doc, item, item.enteredAt));
      for (const item of listings) seen.add(item.listingId);
      list.append(...records);
      controls.replaceChildren();
      if (next) pageAction('Load more linked listings', next);
      report(next ? `${seen.size} loaded` : seen.size ? `${seen.size} linked` : 'No manually entered listings linked to this goal.');
      if (!seen.size) list.append('Add a listing manually, then choose this goal to link it.');
      const title = records[0]?.querySelector('h3');
      if (title) { title.tabIndex = -1; target = title; }
    } catch {
      if (!live) return;
      report(loaded + (seen.size ? 'Next page unavailable' : 'Linked listings unavailable'), 'failed');
      target = pageAction('Try reading linked listings again', after);
    } finally {
      busy = false;
      finish(live ? (group.open ? target : summary) : undefined);
    }
  }

  void load(null);
  return { dispose() { live = false; } };
}
