import { mountApplicationPacket } from './application-packet';
import { savedGroup, savedLabels, readReturn } from './saved-opportunities';
import { browserAssessmentId, sameListing, validBrowserListing, type BrowserInbox, type BrowserListing } from './browser-listings';
import { mountVacancyAssessment } from './vacancy-assessment';
import type { GoalAdapter, GoalSummary } from './local-goals';

function control(doc: Document, label: string, action: () => void, primary = false) {
  const button = doc.createElement('button');
  button.type = 'button';
  button.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
  button.textContent = label;
  button.addEventListener('click', action);
  return button;
}

function evidence(doc: Document, item: BrowserListing) {
  const article = doc.createElement('article');
  article.className = 'detail-body browser-observation';
  const heading = doc.createElement('h3');
  heading.textContent = item.payload.title;
  const excerpt = doc.createElement('p');
  excerpt.textContent = item.payload.excerpt ?? 'No excerpt was available when this listing was read.';
  const source = doc.createElement('dl');
  source.className = 'vacancy-facts';
  const pairs = [
    ['Employer', item.payload.employer ?? 'Unknown'],
    ['Source', item.payload.source.kind === 'odoo-recruitment' ? 'Odoo recruitment' : item.payload.source.kind],
    ['Original listing', item.payload.source.originalUrl],
    ['Read in the browser', item.payload.observedAt],
  ];
  for (const [label, value] of pairs) {
    const term = doc.createElement('dt');
    const details = doc.createElement('dd');
    term.textContent = label;
    details.textContent = value;
    source.append(term, details);
  }
  article.append(heading, excerpt, source);
  return article;
}

export function mountBrowserInbox(host: HTMLElement, api: BrowserInbox, goals: Pick<GoalAdapter, 'listSavedGoals'>, back: () => void) {
  const doc = host.ownerDocument;
  const heading = doc.createElement('h1');
  heading.textContent = 'Browser inbox';
  heading.tabIndex = -1;
  const status = doc.createElement('p');
  status.setAttribute('role', 'status');
  const body = doc.createElement('div');
  body.className = 'browser-inbox';
  const exit = control(doc, 'Back', back);
  host.replaceChildren(heading, status, body, exit);
  heading.focus();
  let active = true;
  let revision = 0;
  let pages: GoalSummary[] = [];
  let cursor: string | null = null;
  let selected = '';
  let submitPending = false;
  let focusChanges = 0;
  const countFocus = () => { focusChanges++; };
  doc.addEventListener('focusin', countFocus, true);

  function focusAfterAction() {
    const original = doc.activeElement;
    const wasInside = host.contains(original);
    const count = focusChanges;
    return (destination: HTMLElement) => {
      if (wasInside && count === focusChanges
          && (doc.activeElement === original || doc.activeElement === doc.body)) destination.focus();
    };
  }

  function current(token: number) { return active && revision === token; }
  function show(text: string, ...nodes: Node[]) {
    status.textContent = text;
    body.replaceChildren(...nodes);
  }

  function goalLabel(goal: GoalSummary) {
    const peers = pages.filter(other => other.title === goal.title);
    if (peers.length < 2) return goal.title;
    const ordinal = peers.findIndex(other => other.id === goal.id) + 1;
    return goal.title + ' · saved ' + goal.createdAt + ' · ' + ordinal + ' of ' + peers.length;
  }

  function showLinked(item: BrowserListing, goal: GoalSummary, focus: (node: HTMLElement) => void) {
    show('Linked to ' + goalLabel(goal) + ' on this device.', evidence(doc, item));
    focus(exit);
  }

  async function check(item: BrowserListing, goal: GoalSummary) {
    const token = ++revision;
    const focus = focusAfterAction();
    show('Checking the selected goal…', evidence(doc, item));
    try {
      const retained = await api.forGoal(goal.id);
      if (!current(token)) return;
      if (retained.some(value => sameListing(item, value))) { showLinked(item, goal, focus); return; }
      const waiting = await api.pending();
      if (!current(token)) return;
      if (waiting && sameListing(waiting, item)) {
        const retry = control(doc, 'Retry linking to ' + goalLabel(goal), () => void assign(item, goal), true);
        show('This listing is still waiting. You can retry the same choice.', evidence(doc, item), retry);
        focus(retry);
        return;
      }
    } catch { /* The same read-only check can be repeated after the store recovers. */ }
    if (current(token)) uncertain(item, goal, focus);
  }

  function uncertain(item: BrowserListing, goal: GoalSummary, focus: (node: HTMLElement) => void) {
    const verify = control(doc, 'Check assignment', () => void check(item, goal), true);
    show('Kareero could not confirm whether this listing was linked to ' + goalLabel(goal) + '.', evidence(doc, item), verify);
    focus(verify);
  }

  async function assign(item: BrowserListing, goal: GoalSummary) {
    if (submitPending) return;
    submitPending = true;
    const token = ++revision;
    const focus = focusAfterAction();
    show('Linking to ' + goalLabel(goal) + '…', evidence(doc, item));
    try {
      await api.assign(item, goal.id);
      if (current(token)) showLinked(item, goal, focus);
    } catch {
      if (current(token)) uncertain(item, goal, focus);
    } finally { submitPending = false; }
  }

  function choose(item: BrowserListing, focus: (node: HTMLElement) => void) {
    show('Choose the goal this listing belongs to.', evidence(doc, item));
    const label = doc.createElement('label');
    const selector = doc.createElement('select');
    selector.id = 'browser-listing-goal';
    label.htmlFor = selector.id;
    label.textContent = 'Saved goal';
    const initial = doc.createElement('option');
    initial.value = '';
    initial.textContent = 'Choose a saved goal';
    selector.append(initial);
    for (const goal of pages) {
      const option = doc.createElement('option');
      option.value = goal.id;
      option.textContent = goalLabel(goal);
      selector.append(option);
    }
    selector.value = selected;
    const save = control(doc, 'Link to selected goal', () => {
      const choice = pages.find(goal => goal.id === selected);
      if (choice) void assign(item, choice);
    }, true);
    save.disabled = !selected;
    selector.addEventListener('change', () => { selected = selector.value; save.disabled = !selected; });
    const field = doc.createElement('div');
    field.className = 'field';
    field.append(label, selector);
    body.append(field, save);
    if (cursor) body.append(control(doc, 'Show more goals', () => void loadGoals(item, cursor)));
    focus(selector);
  }

  async function loadGoals(item: BrowserListing, after: string | null = null) {
    const token = ++revision;
    const focus = focusAfterAction();
    show('Checking saved goals…', evidence(doc, item));
    try {
      const page = await goals.listSavedGoals(after ?? undefined);
      if (!current(token)) return;
      if (!page.ok || (after && page.value.goals.some(goal => pages.some(old => old.id === goal.id)))) throw new Error('Goal page unavailable');
      pages = after ? [...pages, ...page.value.goals] : page.value.goals;
      cursor = page.value.nextGoalId;
      if (!pages.length) {
        show('Create a goal in Today, then return here. Your listing will wait in the inbox.', evidence(doc, item));
        focus(exit);
      } else choose(item, focus);
    } catch {
      if (!current(token)) return;
      const retry = control(doc, 'Check goals again', () => void loadGoals(item, after));
      show('Kareero could not read your saved goals.', evidence(doc, item), retry);
      focus(retry);
    }
  }

  async function load() {
    const token = ++revision;
    const trigger = body.contains(doc.activeElement) ? doc.activeElement : null;
    status.textContent = 'Checking this device…';
    body.setAttribute('aria-busy', 'true');
    function present(message: string, ...nodes: Node[]) {
      const restore = trigger !== null && doc.activeElement === trigger;
      show(message, ...nodes);
      body.removeAttribute('aria-busy');
      if (restore) body.querySelector('button')?.focus();
    }
    try {
      const item = await api.pending();
      if (!current(token)) return;
      if (!item) { present('No browser listing is waiting for review.', control(doc, 'Check again', () => void load())); return; }
      present('This listing reached Kareero on this device. Choose a goal when you are ready.',
        evidence(doc, item), control(doc, 'Choose a goal', () => void loadGoals(item), true), control(doc, 'Review later', back));
    } catch {
      if (current(token)) present('Kareero could not read the inbox.', control(doc, 'Check again', () => void load()));
    }
  }

  void load();
  return { dispose() { active = false; revision++; doc.removeEventListener('focusin', countFocus, true); } };
}

export function mountGoalBrowserListings(
  host: HTMLElement, goalId: string, api: BrowserInbox, openInbox: () => void, entry: HTMLElement = host,
) {
  const doc = host.ownerDocument;
  const { group, summary, body, report } = savedGroup(doc, 'From your browser');
  const inbox = control(doc, 'Review browser inbox', openInbox);
  inbox.dataset.focus = 'review-inbox';
  host.replaceChildren(group);
  entry.append(inbox);

  let live = true;
  let busy = false;
  let assessment: ReturnType<typeof mountVacancyAssessment> | null = null;
  let returnTo: { item: BrowserListing; kind: 'assessment' | 'packet' } | null = null;

  function renderRow(item: BrowserListing, label: string) {
    const article = evidence(doc, item);
    const caption = doc.createElement('p');
    caption.className = 'saved-caption';
    caption.textContent = label;
    const actions = doc.createElement('div');
    actions.className = 'actions saved-actions';
    const open = (kind: 'assessment' | 'packet') => {
      if (!live || busy || assessment || !group.open || !body.contains(article)) return;
      returnTo = { item, kind };
      const review = doc.createElement('section');
      review.className = 'vacancy-search';
      body.replaceChildren(review);
      const mount = kind === 'packet' ? mountApplicationPacket : mountVacancyAssessment;
      assessment = mount(review, { goalId, vacancyId: browserAssessmentId(item) }, () => {
        if (!live) return;
        const owner = doc.activeElement;
        const finish = readReturn(owner instanceof HTMLElement && review.contains(owner) ? owner : undefined);
        assessment?.dispose();
        assessment = null;
        body.replaceChildren();
        void refresh(finish);
      });
    };
    const assess = control(doc, 'Assess for this goal', () => open('assessment'));
    const packet = control(doc, 'Prepare application packet', () => open('packet'));
    for (const button of [assess, packet]) {
      button.setAttribute('aria-label', `${button.textContent} for ${item.payload.title}, from your browser, ${label}`);
    }
    actions.append(assess, packet);
    article.querySelector('h3')!.after(caption, actions);
    body.append(article);
    return returnTo && sameListing(returnTo.item, item) ? (returnTo.kind === 'packet' ? packet : assess) : null;
  }

  async function refresh(finish: (target?: HTMLElement) => void = () => {}) {
    if (!live || busy) { finish(); return; }
    busy = true;
    report('Checking linked listings…', 'checking');
    let target: HTMLElement = summary;
    try {
      const items = await api.forGoal(goalId);
      if (!live) return;
      if (!items.every(validBrowserListing) || new Set(items.map(item => item.operationId)).size !== items.length
        || new Set(items.map(item => item.commitReceiptId)).size !== items.length) throw new Error('Inconsistent browser listing');
      const labels = savedLabels(items.map(({ payload, commitReceiptId }) => ({
        title: payload.title, employer: payload.employer, time: payload.observedAt, id: commitReceiptId,
      })));
      body.replaceChildren();
      for (const [i, item] of items.entries()) target = renderRow(item, labels[i]) ?? target;
      returnTo = null;
      report(items.length ? `${items.length} linked` : 'No browser listings linked to this goal.');
      if (!items.length) body.append('Review the browser inbox to link a listing to this goal.');
    } catch {
      if (!live) return;
      report('Linked listings unavailable', 'failed');
      const retry = control(doc, 'Check again', () => {
        if (!live || busy || !body.contains(retry)) return;
        retry.setAttribute('aria-disabled', 'true');
        void refresh(readReturn(retry));
      });
      retry.setAttribute('aria-label', 'Check again for linked browser listings');
      body.replaceChildren('Kareero could not read the linked browser listings. ', retry);
      target = retry;
    } finally {
      busy = false;
      finish(live ? (group.open ? target : summary) : undefined);
    }
  }

  void refresh();
  return { dispose() { live = false; assessment?.dispose(); assessment = null; } };
}
