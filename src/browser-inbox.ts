import { mountApplicationPacket, type ApplicationProfile, type RegisterGoalPacket } from './application-packet';
import { followPacketVisit } from './application-packet-visit';
import type { CapturedAttachments } from './local-packets';
import { savedGroup, savedLabels, savedSourceReads } from './saved-opportunities';
import { browserAssessmentId, browserSourceLabel, sameListing, validBrowserListing, type BrowserInbox, type BrowserListing } from './browser-listings';
import { mountVacancyAssessment } from './vacancy-assessment';
import type { Goal, GoalAdapter, GoalSummary } from './local-goals';
import { focusWithoutMovingReadingPosition, revealWorkspaceControl } from './workspace-focus';
import { listingDecision, listingGoalChoice, validSummary, type ListingEnterPress, type ListingGoals } from './listing-decision';

function control(doc: Document, label: string, action: () => void, primary = false) {
  const button = doc.createElement('button');
  button.type = 'button';
  button.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
  button.textContent = label;
  button.addEventListener('click', () => { if (button.isConnected && !button.disabled) action(); });
  return button;
}

function evidence(doc: Document, item: BrowserListing) {
  const { payload } = item;
  const publicPosting = payload.schemaVersion === 2;
  const article = doc.createElement('article');
  article.className = 'detail-body browser-observation';
  const heading = doc.createElement('h3');
  heading.textContent = payload.title;
  const excerpt = doc.createElement('p');
  excerpt.textContent = publicPosting ? 'The job description was not captured.'
    : payload.excerpt ?? 'No excerpt was available when this listing was read.';
  const source = doc.createElement('dl');
  source.className = 'vacancy-facts';
  const pairs = [
    ['Employer', publicPosting ? 'Not captured' : payload.employer ?? 'Unknown'],
    ['Source', browserSourceLabel(payload)],
    ['Original listing', payload.source.originalUrl],
    ...(publicPosting ? [['Public posting ID', payload.source.listingId]] : []),
    ['Read in the browser', payload.observedAt],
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

export { evidence as browserListingEvidence, consistentListings as consistentBrowserListings };

export function exactCapture(a: BrowserListing, b: BrowserListing) {
  const left = a.payload, right = b.payload;
  return sameListing(a, b) && left.schemaVersion === right.schemaVersion
    && left.observedAt === right.observedAt && left.title === right.title
    && left.employer === right.employer && left.excerpt === right.excerpt
    && left.source.kind === right.source.kind && left.source.origin === right.source.origin
    && left.source.originalUrl === right.source.originalUrl && left.source.listingId === right.source.listingId;
}

function consistentListings(items: BrowserListing[]) {
  return items.every(validBrowserListing) && new Set(items.map(item => item.operationId)).size === items.length
    && new Set(items.map(item => item.commitReceiptId)).size === items.length;
}

export function followLinkedPreparation(host: HTMLElement) {
  const doc = host.ownerDocument;
  const visit = followPacketVisit(host);
  const visibility = new AbortController();
  let hidden = doc.hidden;
  doc.addEventListener('visibilitychange', () => { if (doc.hidden) hidden = true; }, { signal: visibility.signal });
  return {
    current: () => !hidden && !doc.hidden && doc.hasFocus() && visit.current(),
    stop() { visit.stop(); visibility.abort(); },
  };
}

/** A chosen link the person has not yet seen confirmed. Kept in memory for this run only. */
export type BrowserAssignment = { item: BrowserListing; goal: GoalSummary; label: string };

function sharesIdentity(a: BrowserListing, b: BrowserListing) {
  return a.operationId === b.operationId || a.commitReceiptId === b.commitReceiptId;
}

const linkedMessage = (label: string) => 'Linked to ' + label + ' on this device.';
const unconfirmedMessage = (label: string) => 'Kareero could not confirm whether this listing was linked to ' + label + '.';

const heldMessage = 'The listing is still held safely on this device.';

type LinkRead = 'linked' | 'absent' | 'unknown';
type EarlierChoice = { choice: BrowserAssignment; read: LinkRead; anotherWaiting: boolean } | 'another goal';

type InboxPreparation = { get: GoalAdapter['get'] }
  & ({ openGoal: (goal: Goal, listing: BrowserListing) => void }
    | { profile?: ApplicationProfile; registerPacket?: RegisterGoalPacket });

export function mountBrowserInbox(
  host: HTMLElement, api: BrowserInbox, goals: ListingGoals, back: (exit: HTMLButtonElement) => void,
  openingPress?: ListingEnterPress, preparation?: InboxPreparation, assignments: BrowserAssignment[] = [],
) {
  const doc = host.ownerDocument;
  const exit = control(doc, 'Back', () => {
    if (screen.hasBack() && available(exit)) leave(exit);
  });
  exit.dataset.inboxExit = '';
  if ('sessionGoalId' in goals) exit.setAttribute('aria-label', 'Back to agent session');
  const screen = listingDecision(host, 'browser-inbox', exit, openingPress);
  const title = 'Browser inbox';
  const sessionGoalId = 'sessionGoalId' in goals ? goals.sessionGoalId : undefined;
  let live = true;
  let busy = false;
  let continuation: HTMLButtonElement | undefined;
  let editor: ReturnType<typeof mountApplicationPacket> | undefined;
  let stopPreparationRead: (() => void) | undefined;

  function leave(exit: HTMLButtonElement) {
    screen.stopInboxRead();
    back(exit);
  }

  function available(button: HTMLButtonElement) {
    return live && host.contains(screen.controls) && screen.controls.contains(button)
      && !button.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"]');
  }

  // A later review can reuse the same controls container. Only the current
  // invitation to continue may load, choose, check or retry for this inbox.
  function nextAction(name: string, run: () => void) {
    const button = control(doc, name, () => {
      if (busy || continuation !== button || !available(button)) return;
      continuation = undefined;
      run();
    }, true);
    continuation = button;
    return button;
  }

  function retire(choice: BrowserAssignment) {
    const index = assignments.indexOf(choice);
    if (index >= 0) assignments.splice(index, 1);
  }

  function choicesFor(item: BrowserListing) {
    return assignments.filter(choice => sharesIdentity(choice.item, item));
  }

  // A listing has one goal, so a seen confirmation settles every choice made for it.
  function retireListing(item: BrowserListing) {
    choicesFor(item).forEach(retire);
  }

  function offeredChoices() {
    return assignments.filter(choice => sessionGoalId === undefined || choice.goal.id === sessionGoalId);
  }

  // Why a link stays unconfirmed when the goal cannot be read. It describes the button and is not part of its name.
  function unreadableExplanation(of: HTMLButtonElement) {
    return { of, text: (sessionGoalId === undefined
      ? 'The listings of the goal you chose cannot be read, so this listing may already be linked to it.'
        + ' Another goal is not offered until they can be read.'
      : 'The listings of the goal you chose cannot be read.') + ' Try Check assignment again later. ' + heldMessage };
  }

  function newestFirst(listing: BrowserListing) {
    return offeredChoices().filter(other => sharesIdentity(other.item, listing)).reverse();
  }

  // A later choice may have taken the listing an earlier one still names, or the reverse.
  async function otherHolder(choice: BrowserAssignment) {
    for (const other of newestFirst(choice.item)) {
      if (!live) return;
      if (other !== choice && await readLink(other).catch(() => 'unknown' as const) === 'linked') return other;
    }
  }

  // Reads only. 'absent' means the chosen goal does not hold this listing.
  async function readLink({ item, goal }: BrowserAssignment): Promise<LinkRead> {
    const retained = await api.forGoal(goal.id);
    if (!consistentListings(retained)) return 'unknown';
    const matches = retained.filter(other => sharesIdentity(other, item));
    if (!matches.length) return 'absent';
    return matches.length === 1 && exactCapture(matches[0], item) ? 'linked' : 'unknown';
  }

  function openInline(goal: Goal, item: BrowserListing, action: HTMLButtonElement,
    profile?: ApplicationProfile, registerPacket?: RegisterGoalPacket) {
    const panel = doc.createElement('section');
    panel.className = 'vacancy-search';
    const originalTop = action.getBoundingClientRect().top;
    screen.showPreparation(true);
    host.append(panel);
    editor = mountApplicationPacket(panel, { goalId: goal.id, vacancyId: browserAssessmentId(item) }, () => {
      if (!live || !editor || panel.parentElement !== host) return;
      editor.dispose();
      editor = undefined;
      panel.remove();
      screen.showPreparation(false);
      if (!available(action)) return;
      const view = doc.defaultView!;
      const shift = action.getBoundingClientRect().top - originalTop;
      if (Math.abs(shift) > 1) view.scrollTo({ top: view.scrollY + shift, behavior: 'instant' });
      focusWithoutMovingReadingPosition(action);
      revealWorkspaceControl(action);
    }, undefined, undefined, { origin: 'goal', listing: item, goalTitle: goal.title }, undefined, undefined, profile,
      undefined, registerPacket && { register: registerPacket });
  }

  function review(received: BrowserListing, finish: ReturnType<typeof screen.beginInboxRead>, earlier?: EarlierChoice) {
    const item = structuredClone(received);
    const article = evidence(doc, item);
    const payload = item.payload;
    article.querySelector('h3')!.textContent = 'Listing details';
    const observation = {
      title: payload.title, evidence: article,
      source: [payload.employer, browserSourceLabel(payload), 'Job ' + payload.source.listingId].filter(Boolean).join(' · '),
    };
    function present(message: string, controls: HTMLElement[] = []) {
      screen.show(title, message, { item: observation, controls });
    }

    function preparationAction(goal: GoalSummary, confirmed: string) {
      const owner = preparation;
      if (!owner) return;
      const prepare = screen.action('Prepare or reopen CV and letter', event => {
        if (!busy && !editor && available(prepare) && screen.preparationActivation(prepare, event))
          void prepareApplication(owner, prepare, goal, confirmed);
      }, true);
      return prepare;
    }

    async function prepareApplication(owner: InboxPreparation, action: HTMLButtonElement, goal: GoalSummary, confirmed: string) {
      busy = true;
      const current = screen.currentReview();
      const visit = followLinkedPreparation(screen.controls);
      stopPreparationRead = visit.stop;
      action.setAttribute('aria-busy', 'true');
      const stillHere = () => live && current() && available(action) && visit.current();
      try {
        const [selected, linked] = await Promise.all([owner.get(goal.id), api.forGoal(goal.id)]);
        if (!stillHere()) return;
        const matches = consistentListings(linked) && linked.filter(other => sharesIdentity(other, item));
        if (!selected.ok || !validSummary(selected.value) || selected.value.id !== goal.id
          || selected.value.title !== goal.title || selected.value.createdAt !== goal.createdAt
          || !matches || matches.length !== 1 || !exactCapture(matches[0], item)) {
          screen.report('Kareero could not confirm the linked listing and its goal. Try again or go back.');
          return;
        }
        screen.report(confirmed);
        if (!stillHere()) return;
        if ('openGoal' in owner) owner.openGoal(selected.value, structuredClone(item));
        else openInline(selected.value, structuredClone(item), action, owner.profile, owner.registerPacket);
      } catch {
        if (stillHere()) screen.report('Kareero could not confirm the linked listing and its goal. Try again or go back.');
      } finally {
        action.removeAttribute('aria-busy');
        if (stopPreparationRead === visit.stop) stopPreparationRead = undefined;
        visit.stop();
        busy = false;
      }
    }

    let anotherWaiting = typeof earlier === 'object' && earlier.anotherWaiting;

    // Ways from this result to the other listings still to be decided.
    function otherReviews(choice: BrowserAssignment | undefined) {
      const reviews: HTMLButtonElement[] = [];
      if (anotherWaiting) {
        const skip = screen.action('Review the waiting listing', () => void load(skip, true));
        reviews.push(skip);
      }
      if (offeredChoices().some(other => other !== choice)) {
        const next = screen.action('Review the next unconfirmed link', () => void load(next, false, choice ?? null));
        reviews.push(next);
      }
      return reviews;
    }

    function chooseGoal(exclude?: string) {
      const focus = screen.afterAction(true);
      const chooser = listingGoalChoice({ kind: 'browser', goals, screen, onLink: link, exclude });
      present('', chooser.controls);
      void chooser.load(focus);
    }

    // The choice stays in `assignments` until this view shows its confirmation.
    function assignment(choice: BrowserAssignment) {
      const { goal, label } = choice;
      type Finish = ReturnType<typeof screen.afterAssignment>;

      function done(finish: Finish, holder = choice) {
        const confirmed = linkedMessage(holder.label);
        finish(exit, confirmed, { prepare: preparationAction(holder.goal, confirmed), shown: () => retireListing(item) });
      }
      function uncertain(finish: Finish, message = unconfirmedMessage(label), unreadable = false) {
        const verify = nextAction('Check assignment', check);
        finish(verify, message, { others: otherReviews(choice),
          explanation: unreadable ? unreadableExplanation(verify) : undefined });
      }
      // The store gives a listing one goal. A refusal here means an earlier choice took it.
      function refused(finish: Finish, taken: BrowserAssignment[]) {
        if (sessionGoalId !== undefined) {
          // Every other kept choice is for another goal, which this session neither names nor checks.
          finish(exit, 'This listing is already linked to another goal, so it was not linked to ' + label
            + '. Open Browser inbox from Today to check it.', { others: otherReviews(undefined) });
          return;
        }
        const verify = nextAction('Check assignment', assignment(taken[0]).check);
        const where = taken.length === 1 ? taken[0].label : 'a goal you chose earlier';
        finish(verify, 'This listing is already linked to ' + where + ', so it was not linked to ' + label
          + '. Check the assignment to confirm it.', { others: otherReviews(taken[0]) });
      }
      function stillWaiting(finish: Finish) {
        if (sessionGoalId !== undefined && choicesFor(item).some(other => other.goal.id !== sessionGoalId)) {
          uncertain(finish, 'This listing is still waiting. It has an unconfirmed link to another goal.'
            + ' Open Browser inbox from Today to check it.');
          return;
        }
        const retry = nextAction('Retry linking to ' + label, assign);
        const others = otherReviews(choice);
        const elsewhere = sessionGoalId === undefined;
        if (elsewhere) {
          const another = screen.action('Choose another goal', () => {
            if (busy) return;
            continuation = undefined;
            chooseGoal(goal.id);
          });
          others.unshift(another);
        }
        finish(retry, 'This listing is still waiting. You can retry the same choice'
          + (elsewhere ? ' or choose another goal.' : '.'), { others });
      }

      async function check() {
        if (!live || busy) return;
        busy = true;
        const finish = screen.afterAssignment();
        present('Checking the selected goal…');
        try {
          const read = await readLink(choice).catch(() => 'unreadable' as const);
          if (!live) return;
          if (read === 'linked') { done(finish); return; }
          const holder = await otherHolder(choice);
          if (!live) return;
          if (holder) { done(finish, holder); return; }
          const waiting = await api.pending().catch(() => undefined);
          if (!live) return;
          const valid = waiting && validBrowserListing(waiting) ? waiting : null;
          if (waiting !== undefined) anotherWaiting = Boolean(valid) && !sharesIdentity(valid!, item);
          // The store keeps a listing waiting only while it has no goal, so an exact
          // waiting listing is not linked even when the goal could not be read.
          if (read !== 'unknown' && valid && exactCapture(valid, item)) stillWaiting(finish);
          else if (read !== 'absent') uncertain(finish, unconfirmedMessage(label), true);
          else if (waiting === undefined) {
            uncertain(finish, unconfirmedMessage(label) + ' The browser inbox cannot be read. ' + heldMessage);
          } else uncertain(finish);
        } catch { if (live) uncertain(finish); }
        finally { busy = false; }
      }
      async function assign() {
        if (!live || busy) return;
        busy = true;
        const finish = screen.afterAssignment();
        present('Linking to ' + label + '…');
        try {
          await api.assign(item, goal.id);
          if (live) done(finish);
        } catch (error) {
          const taken = choicesFor(item).filter(other => other !== choice);
          if (error === 'stale_item' && taken.length) {
            retire(choice);
            if (live) refused(finish, taken);
          } else if (live) uncertain(finish);
        }
        finally { busy = false; }
      }
      return { check, assign };
    }

    function link(goal: GoalSummary, label: string) {
      choicesFor(item).filter(other => other.goal.id === goal.id).forEach(retire);
      const choice = { item: structuredClone(item), goal: { ...goal }, label };
      assignments.push(choice);
      void assignment(choice).assign();
    }

    if (earlier === 'another goal') {
      finish(title, 'This listing has an unconfirmed link to another goal. Open Browser inbox from Today to check it.',
        { item: observation, controls: otherReviews(undefined) }, exit);
      return;
    }
    if (earlier?.read === 'linked') {
      const message = linkedMessage(earlier.choice.label);
      const again = nextAction('Check again', () => void load(again));
      const prepare = preparationAction(earlier.choice.goal, message);
      if (prepare) again.className = 'button button-secondary';
      finish(title, message, { item: observation, controls: prepare ? [prepare, again] : [again] }, prepare ?? again,
        undefined, () => retireListing(item));
      return;
    }
    if (earlier) {
      const verify = nextAction('Check assignment', assignment(earlier.choice).check);
      finish(title, unconfirmedMessage(earlier.choice.label), {
        item: observation, controls: [verify, ...otherReviews(earlier.choice)],
        explanation: earlier.read === 'unknown' ? unreadableExplanation(verify) : undefined,
      }, verify);
      return;
    }

    const choose = nextAction('Choose a goal', () => chooseGoal());
    const defer = screen.action('Review later', () => leave(defer));
    defer.dataset.inboxExit = '';
    finish(title, 'Received on this device. This listing is waiting for a goal.', {
      item: observation, controls: [choose], exit: { label: 'Review later' },
    }, choose, defer);
  }

  // Whether the last reading of the inbox failed.
  let unread = false;
  // `after` is the choice on screen, or null when the screen shows none of the offered choices.
  async function load(action?: HTMLButtonElement, skipEarlier = false, after?: BrowserAssignment | null) {
    if (!live || busy) return;
    busy = true;
    const finish = screen.beginInboxRead('Checking the browser inbox on this device…', action);
    const empty = (message: string) => {
      const retry = nextAction('Check again', () => void load(retry));
      finish(title, message, { controls: [retry] }, retry);
    };
    try {
      const item = await api.pending();
      if (!live) return;
      if (item && !validBrowserListing(item)) throw new Error('Inconsistent listing');
      unread = false;
      const offered = offeredChoices();
      const tied = item ? choicesFor(item) : [];
      const forWaiting = tied.filter(choice => offered.includes(choice)).at(-1) ?? tied.at(-1);
      let choice = after !== undefined ? offered[after ? (offered.indexOf(after) + 1) % offered.length : 0]
        : forWaiting || (skipEarlier || !offered.length ? undefined : newestFirst(offered[0].item)[0]);
      if (!choice) {
        if (item) review(item, finish);
        else empty('No browser listing is waiting for review.');
        return;
      }
      if (!offered.includes(choice)) { review(choice.item, finish, 'another goal'); return; }
      let read = await readLink(choice).catch(() => 'unknown' as const);
      if (after === undefined && read !== 'linked') {
        const holder = await otherHolder(choice);
        if (holder) { choice = holder; read = 'linked'; }
      }
      if (!live) return;
      review(choice.item, finish, { choice, read, anotherWaiting: Boolean(item) && !sharesIdentity(choice.item, item!) });
    } catch {
      // A start ends a save which was stopped while Kareero stayed open.
      if (live) empty('Kareero could not read the inbox.'
        + (unread ? ' If it still cannot be read, close Kareero and open it again.' : ''));
      unread = true;
    } finally { busy = false; }
  }
  screen.show(title, '', {});
  void load();
  return { dispose() {
    live = false;
    stopPreparationRead?.();
    editor?.dispose();
    screen.dispose();
  } };
}

export function mountGoalBrowserListings(
  host: HTMLElement, goalId: string, api: BrowserInbox, openInbox: () => void, entry: HTMLElement = host,
  goalTitle?: string,
  continueToMail?: (review: CapturedAttachments, stillHere: () => boolean, opener: HTMLButtonElement) => void,
  profile?: ApplicationProfile,
  registerPacket?: RegisterGoalPacket,
) {
  const doc = host.ownerDocument;
  const { group, toggle, body, report, setExpanded } = savedGroup(doc, 'From your browser');
  toggle.dataset.focus = 'browser-documents';
  const reads = savedSourceReads(group);
  const inbox = control(doc, 'Review browser inbox', openInbox);
  inbox.dataset.focus = 'review-inbox';
  host.replaceChildren(group);
  entry.append(inbox);

  let live = true;
  let busy = false;
  let assessment: { dispose(): void; interruptGoalDeparture?(): void } | null = null;
  let returnTo: { item: BrowserListing; kind: 'assessment' | 'packet' } | null = null;
  let resuming: {
    item: BrowserListing; review?: CapturedAttachments; visit: ReturnType<typeof followPacketVisit>; open?: () => void;
  } | undefined;
  toggle.addEventListener('click', () => {
    if (body.hidden) { assessment?.interruptGoalDeparture?.(); return; }
    const view = doc.defaultView;
    if (!view || !live || busy || assessment || resuming || group.dataset.state !== 'ready'
      || doc.activeElement !== toggle || !group.isConnected || group.parentElement !== host
      || toggle.parentElement !== group || body.parentElement !== group
      || toggle.closest('[hidden], [inert], [aria-hidden="true"]')) return;
    const first = body.firstElementChild;
    if (!(first instanceof HTMLElement) || !first.matches('article.browser-observation')) return;
    // Keep the original button and its focus outline. For long listings, include
    // the title, distinguishing caption and actions only when they fit with it.
    const height = view.visualViewport?.height ?? view.innerHeight;
    const buttonTop = toggle.getBoundingClientRect().top;
    const fits = (element: HTMLElement) => element.getBoundingClientRect().bottom - buttonTop + 20 <= height;
    const decision = first.querySelector<HTMLElement>(':scope > [data-focus-context]');
    const context = fits(first) ? first : decision && fits(decision) ? decision : null;
    revealWorkspaceControl(toggle, context);
  });

  function renderRow(item: BrowserListing, label: string) {
    const article = evidence(doc, item);
    // Name saved text facts independently of the action that also names the employer.
    for (const term of article.querySelectorAll(':scope > dl > dt')) {
      if (!term.childElementCount && term.textContent) {
        term.setAttribute('aria-label', term.textContent);
      }
    }
    for (const value of article.querySelectorAll(':scope > dl > dd')) {
      const text = value.textContent;
      if (!value.childElementCount && text && !/[\t\r\n\p{Zl}\p{Zp}]/u.test(text) && [...text].length <= 200) {
        value.setAttribute('aria-label', text);
      }
    }
    const caption = doc.createElement('p');
    caption.className = 'saved-caption';
    caption.textContent = label;
    const actions = doc.createElement('div');
    actions.className = 'actions saved-actions';
    const open = (kind: 'assessment' | 'packet', returnReview?: CapturedAttachments) => {
      if (!live || busy || assessment || !group.isConnected || body.hidden || !body.contains(article)) return;
      const retainedItem = structuredClone(item);
      returnTo = { item: retainedItem, kind };
      const review = doc.createElement('section');
      review.className = 'vacancy-search';
      body.replaceChildren(review);
      const scope = { goalId, vacancyId: browserAssessmentId(retainedItem) };
      const back = () => {
        if (!live || !body.contains(review)) return;
        const owner = doc.activeElement;
        void refresh(owner instanceof HTMLElement && review.contains(owner) ? owner : undefined);
      };
      const mail = continueToMail && ((files: CapturedAttachments, current: () => boolean, opener: HTMLButtonElement) => {
        const stillHere = () => live && body.contains(review) && (!current || current());
        const capture = files.packet.reviewed.source.browserObservation;
        if (stillHere() && files.packet.operation.goalId === goalId && files.packet.operation.vacancyId === scope.vacancyId
            && capture && exactCapture(retainedItem, capture)) continueToMail(files, stillHere, opener);
      });
      assessment = kind === 'packet'
        ? mountApplicationPacket(review, scope, back, undefined, undefined, { origin: 'goal', listing: retainedItem, goalTitle },
          mail, returnReview, profile, undefined, registerPacket && { register: registerPacket, reveal: () => setExpanded(true) })
        : mountVacancyAssessment(review, scope, back, undefined,
          registerPacket && { register: registerPacket, reveal: () => setExpanded(true) });
    };
    if (resuming && exactCapture(resuming.item, item)) {
      const selected = resuming.review;
      resuming.open = () => open('packet', selected);
    }
    const assess = control(doc, 'Assess for this goal', () => open('assessment'));
    const packet = control(doc, 'Prepare or reopen CV and letter', () => open('packet'));
    for (const button of [assess, packet]) {
      button.setAttribute('aria-label', `${button.textContent} for ${item.payload.title}, from your browser, ${label}`);
    }
    actions.append(assess, packet);
    const decision = doc.createElement('div');
    decision.dataset.focusContext = '';
    const identity = doc.createElement('div');
    identity.dataset.focusIdentity = '';
    identity.append(article.querySelector('h3')!, caption);
    decision.append(identity, actions);
    article.prepend(decision);
    body.append(article);
    return returnTo && exactCapture(returnTo.item, item) ? (returnTo.kind === 'packet' ? packet : assess) : null;
  }

  async function refresh(owner?: HTMLElement) {
    if (!live || busy) return;
    busy = true;
    const read = reads.begin(owner);
    read.update(() => {
      if (assessment) {
        assessment.dispose();
        assessment = null;
        body.replaceChildren();
      }
      report('Checking linked listings…', 'checking');
    });
    let target: HTMLElement = toggle;
    try {
      const items = await api.forGoal(goalId);
      if (!live) return;
      if (!consistentListings(items)) throw new Error('Inconsistent browser listing');
      const labels = savedLabels(items.map(({ payload, commitReceiptId }) => ({
        title: payload.title, employer: payload.employer, time: payload.observedAt, id: commitReceiptId,
      })));
      read.update(() => {
        body.replaceChildren();
        for (const [i, item] of items.entries()) {
          const label = item.payload.schemaVersion === 2
            ? [browserSourceLabel(item.payload), item.payload.source.listingId, labels[i]].join(' · ')
            : labels[i];
          target = renderRow(item, label) ?? target;
        }
        const missing = (returnTo && target === toggle) || (resuming && !resuming.open);
        returnTo = null;
        const count = items.length ? `${items.length} linked` : 'No browser listings linked to this goal.';
        report(missing ? 'The previously opened Browser listing could not be matched. ' + count : count);
        if (!items.length) body.append('Review the browser inbox to link a listing to this goal.');
      });
    } catch {
      if (!live) return;
      read.update(() => {
        report('Linked listings unavailable', 'failed');
        const retry = control(doc, 'Check again', () => {
          if (!live || busy || !group.isConnected || body.hidden || !body.contains(retry)) return;
          retry.setAttribute('aria-disabled', 'true');
          void refresh(retry);
        });
        retry.setAttribute('aria-label', 'Check again for linked browser listings');
        body.replaceChildren('Kareero could not read the linked browser listings. ', retry);
        target = retry;
      });
    } finally {
      busy = false;
      read.finish(live ? (body.hidden ? toggle : target) : undefined);
      const requested = resuming;
      resuming = undefined;
      if (requested) {
        const current = requested.visit.current();
        requested.visit.stop();
        if (current && live && group.isConnected && !body.hidden) requested.open?.();
      }
    }
  }

  void refresh();
  function ownArrival(item: BrowserListing, review?: CapturedAttachments) {
    if (!live || !busy || resuming || assessment || !group.isConnected || body.hidden || doc.activeElement !== toggle) return;
    const visit = review ? followPacketVisit(group) : followLinkedPreparation(group);
    resuming = { item: structuredClone(item), review, visit };
  }

  return {
    setExpanded,
    prepareLinked(item: BrowserListing) { ownArrival(item); },
    resume(review: CapturedAttachments) {
      const saved = review.packet;
      const item = saved.reviewed.source.browserObservation;
      if (!item || saved.operation.goalId !== goalId || saved.operation.vacancyId !== browserAssessmentId(item)) return;
      ownArrival(item, structuredClone(review));
    },
    dispose() {
      live = false;
      resuming?.visit.stop();
      resuming = undefined;
      reads.dispose();
      assessment?.dispose();
      assessment = null;
    },
  };
}
