import type { RetainedHeader } from './retained-search-entry';
import type { RetainedReview, RetainedSearchRequests, RetainedSelection } from './retained-search-requests';
import type { RetainedDisplay, RetainedRemovalReference, RetainedSearchActions } from './retained-search-actions';
import type { RetainedDestinationChecks } from './retained-destination-checks';
import { mountRetainedDestinationChecks } from './retained-destination-view';
import { retainedListingActions } from './retained-listing-actions';
import { mountRetainedRemoval } from './retained-search-removal';
import { retainedEvidence } from './retained-search-evidence';
import { briefFields, sameFields, type VacancyBrief } from './vacancy-reads';
import { focusWorkspaceControl, measureWorkspaceFocus } from './workspace-focus';
import { savedSourceReads } from './saved-opportunities';
import './retained-search.css';

export type RetainedSearchMount = {
  goalTitle: string;
  requests: RetainedSearchRequests;
  rowActions?: RetainedSearchActions;
  destinationChecks?: RetainedDestinationChecks;
};

type History = Awaited<ReturnType<RetainedSearchRequests['history']>>;
type Origin = RetainedSelection & { brief: RetainedHeader['brief']; created?: number; briefId?: string };

function sameOriginal(expected: Origin, actual: RetainedHeader) {
  return actual.collection === expected.collection && actual.originalRead === expected.originalRead
    && (expected.briefId === undefined || actual.briefId === expected.briefId)
    && (expected.created === undefined || actual.created === expected.created)
    && actual.brief.terms === expected.brief.terms && actual.brief.canton === expected.brief.canton
    && actual.brief.location === expected.brief.location && actual.brief.internshipOnly === expected.brief.internshipOnly;
}

/** One visit owns the review. The underlying brief and its selection stay mounted. */
export function mountRetainedSearch(host: HTMLElement, body: HTMLElement, status: HTMLElement,
  { requests, goalTitle, rowActions, destinationChecks }: RetainedSearchMount, labels: Parameters<typeof retainedEvidence>[1],
  references?: HTMLElement, refresh?: () => void) {
  const doc = host.ownerDocument;
  const { tag, parameters, identity, review, outcome } = retainedEvidence(doc, labels);
  const surface = tag('div', '', 'retained-search-view');
  const library = tag('section'), detail = tag('section');
  surface.append(library, detail);
  surface.hidden = true;
  host.insertBefore(surface, status);

  const reading = savedSourceReads(surface);
  let live = true;
  let generation = 0;
  let historyVersion = 0;
  let consent: RetainedReview | undefined;
  let origin: HTMLButtonElement | undefined;
  let referencesWereVisible = false;
  let restoreChoice: (() => void) | undefined;

  function active(visit: number) {
    return live && !surface.hidden && surface.isConnected && generation === visit;
  }
  function button(label: string, run: (source: HTMLButtonElement) => void, primary = false) {
    const item = tag('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    item.type = 'button';
    item.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    });
    item.addEventListener('click', event => {
      if (!live || !host.contains(item) || !item.isConnected || item.closest('[hidden]') ||
        item.getAttribute('aria-disabled') === 'true' || event.detail > 1) return;
      run(item);
    });
    return item;
  }
  function actions(...items: HTMLButtonElement[]) {
    const controls = tag('div', '', 'actions');
    controls.append(...items);
    return controls;
  }
  function heading(title: string, content: HTMLElement) {
    const text = tag('h2', title);
    text.tabIndex = -1;
    content.append(tag('p', goalTitle + ' · Panta', 'supporting'), text);
    return text;
  }
  let leaveDisplay: (() => void) | undefined;
  function retireDisplay() {
    const leave = leaveDisplay;
    leaveDisplay = undefined;
    leave?.();
  }
  function retireReview() {
    const current = consent;
    consent = undefined;
    if (current) void requests.dismiss(current.consent).catch(() => {});
  }
  function begin(source: HTMLButtonElement) {
    origin = source;
    referencesWereVisible = !!references && !references.hidden;
    if (references) references.hidden = true;
    surface.hidden = false;
    body.hidden = true;
    status.textContent = '';
    return ++generation;
  }
  function reset() {
    ++generation;
    reading.dispose();
    retireReview();
    retireDisplay();
    closeChecks();
    if (surface.contains(status)) host.append(status);
    library.replaceChildren();
    detail.replaceChildren();
    surface.hidden = true;
    body.hidden = false;
    if (references && referencesWereVisible) references.hidden = false;
    referencesWereVisible = false;
    origin = undefined;
  }
  function backToSearch(edit = false, restore = true) {
    const trigger = origin;
    const dismissed = !!consent;
    reset();
    if (!edit && trigger?.type === 'submit') restoreChoice?.();
    status.textContent = dismissed && !edit ? 'Review dismissed. No request was sent.' : '';
    if (restore && trigger?.isConnected && !trigger.closest('[hidden]')) focusWorkspaceControl(trigger);
  }
  function back() {
    return button('Back to search', () => backToSearch());
  }

  function optIn(parent: HTMLFormElement, formId: string) {
    const choice = tag('div', '', 'retained-choice');
    const row = tag('div', '', 'vacancy-check');
    const input = tag('input');
    input.type = 'checkbox';
    input.id = formId + '-retain';
    input.name = 'retain';
    input.disabled = true;
    const label = tag('label', 'Keep this search on this device');
    label.htmlFor = input.id;
    const explanation = tag('p', '', 'supporting');
    explanation.id = formId + '-retain-policy';
    input.setAttribute('aria-describedby', explanation.id);
    row.append(input, label);
    choice.append(row, explanation);
    parent.append(choice);
    let allowed = false;
    function inspect() {
      const current = ++historyVersion;
      allowed = false;
      input.checked = false;
      input.disabled = true;
      row.hidden = true;
      explanation.textContent = 'Checking whether searches can be kept on this device…';
      const settle = (kind?: History) => {
        if (!live || current !== historyVersion || !host.contains(choice)) return;
        const preserve = measureWorkspaceFocus(choice);
        allowed = kind === 'fresh' || kind === 'protected';
        row.hidden = !allowed;
        input.disabled = !allowed;
        explanation.textContent = kind === 'ordinary'
          ? 'Keeping searches requires a history upgrade. You can still search without keeping the results.'
          : !allowed ? 'Kareero could not check search history. You can still review a search without keeping it.'
          : 'Keep the terms, filters and results with this goal.'
            + (kind === 'fresh' ? ' If you keep this search, older versions of Kareero cannot search Panta on this profile. If you search without keeping it first, retention will need a history upgrade.' : '');
        preserve?.();
      };
      void requests.history().then(settle, () => settle());
    }
    restoreChoice = inspect;
    inspect();
    return (brief: VacancyBrief, trigger: HTMLButtonElement) => {
      if (!input.checked) return false;
      if (!allowed || input.disabled || !surface.hidden || !input.isConnected || !host.contains(input)) {
        status.textContent = 'Review the current search settings before continuing.';
        return true;
      }
      void preview(brief, trigger);
      return true;
    };
  }

  function shelf(parent: HTMLElement) {
    const open = button('Retained Panta searches', source => void list(source));
    const area = tag('div', '', 'retained-start');
    area.append(open, tag('span', 'On this device', 'supporting'));
    parent.append(area);
  }

  // A local receipt can outlive the displayed page. Never reconstruct a removed
  // card from a late list, including while its original removal is unresolved.
  const suppressed = new Map<string, string>();
  const pendingRemovals = new Map<string, RetainedRemovalReference>();
  let shelfTitle: HTMLElement | undefined;
  let checksPanel: { dispose(): void } | undefined;
  let libraryStatusOwner = 0;
  function claimLibraryStatus() {
    const owner = ++libraryStatusOwner;
    return (text: string) => {
      if (owner === libraryStatusOwner) status.textContent = text;
    };
  }
  const destinations = tag('div', '', 'retained-destinations');
  function closeChecks() {
    checksPanel?.dispose();
    checksPanel = undefined;
  }
  function offerChecks() {
    if (!destinationChecks) return;
    const visit = generation;
    checksPanel = mountRetainedDestinationChecks(destinations, {
      api: destinationChecks, goalTitle, status, active: () => active(visit) && !library.hidden,
      claimStatus: claimLibraryStatus,
    });
  }
  const rows = tag('div', '', 'retained-list');
  const receipts = tag('div', '', 'retained-receipts');
  const empty = tag('p', 'No searches kept for this goal yet.');
  let loaded = false;
  function showEmpty() {
    if (loaded && !pendingRemovals.size && !rows.childElementCount) rows.append(empty);
  }
  function showReceipts() {
    receipts.replaceChildren();
    if (!rowActions) return;
    const api = rowActions;
    const checks = new Map<HTMLButtonElement, string>();
    function reserve(current?: HTMLButtonElement) {
      for (const [control, operation] of checks) {
        const label = !current ? 'Check removal' : current === control ? 'Checking removal…' : 'Check unavailable';
        control.textContent = label;
        control.setAttribute('aria-label', label + ' · ' + operation);
        if (current) control.setAttribute('aria-disabled', 'true');
        else control.removeAttribute('aria-disabled');
      }
    }
    for (const reference of pendingRemovals.values()) {
      const area = tag('div');
      const check = button('Check removal', source => { void checkReceipt(source); });
      check.setAttribute('aria-label', 'Check removal · ' + reference.operation);
      checks.set(check, reference.operation);
      const outcome = tag('p', 'Removal unconfirmed · Local reference ' + reference.operation);
      area.append(outcome, check);
      receipts.append(area);

      async function checkReceipt(source: HTMLButtonElement) {
        const visit = generation;
        const read = reading.begin(source);
        reserve(source);
        const publish = claimLibraryStatus();
        publish('Checking removal on this device…');
        let confirmed = false;
        try { confirmed = await api.checkForget({ ...reference }) === 'confirmed'; }
        catch { /* Leave the same receipt available. */ }
        if (!active(visit) || !receipts.contains(source) || library.hidden) return;
        read.update(() => {
          if (confirmed) {
            pendingRemovals.delete(reference.operation);
            checks.delete(source);
            source.remove();
            outcome.textContent = `Local reference ${reference.operation} · Retained search removed.`;
            showEmpty();
            publish('Retained search removed.');
          } else {
            const message = 'Removal could not be confirmed. You can check again on this device.';
            outcome.textContent = `Local reference ${reference.operation} · ${message}`;
            publish(message);
          }
          reserve();
        });
        read.finish(confirmed ? shelfTitle : source);
      }
    }
    showEmpty();
  }

  async function list(source: HTMLButtonElement) {
    const visit = begin(source);
    const publish = claimLibraryStatus();
    loaded = false;
    library.hidden = false;
    detail.hidden = true;
    const title = heading('Retained Panta searches', library);
    shelfTitle = title;
    rows.replaceChildren(tag('p', 'Checking this goal on your device…'));
    showReceipts();
    library.append(actions(back()), receipts, destinations, rows);
    offerChecks();
    focusWorkspaceControl(title);
    try {
      const records = await requests.list();
      if (!active(visit)) return;
      const preserve = measureWorkspaceFocus(rows);
      loaded = true;
      rows.replaceChildren();
      const available = records.filter(record => suppressed.get(record.collection) !== record.originalRead);
      for (const record of available) {
        const card = tag('article', '', 'retained-summary');
        const open = button('Open search', owner => inspect(record, owner));
        open.setAttribute('aria-label', 'Open search for ' + record.brief.terms + ' · ' + record.collection);
        const info = tag('div');
        info.append(tag('h3', record.brief.terms), tag('p', parameters(record.brief)), identity(record));
        card.append(info, open);
        rows.append(card);
      }
      showEmpty();
      preserve?.();
      publish(available.length === 1 ? 'One retained search.' : available.length + ' retained searches.');
    } catch {
      if (!active(visit)) return;
      rows.replaceChildren(tag('p', 'Kareero could not check the retained searches for this goal.'));
      publish('Retained searches unavailable.');
    }
  }

  async function preview(brief: VacancyBrief, trigger: HTMLButtonElement) {
    const visit = begin(trigger);
    library.hidden = true;
    detail.hidden = false;
    const title = heading('Review your Panta request', detail);
    const content = tag('div');
    detail.append(content, actions(back()));
    status.textContent = 'Preparing a local review…';
    focusWorkspaceControl(title);
    let next: RetainedReview;
    try {
      next = await requests.review({ ...brief });
    } catch {
      if (!active(visit)) return;
      content.append(tag('p', 'Kareero could not prepare this search. Check the terms and filters or try again later.'));
      status.textContent = 'Review unavailable. No request was sent.';
      return;
    }
    if (!active(visit) || !body.contains(trigger) || next.brief.terms !== brief.terms ||
      next.brief.location !== brief.location || next.brief.canton !== brief.canton ||
      next.brief.internshipOnly !== brief.internshipOnly || !sameFields(briefFields(brief), next.fields)) {
      void requests.dismiss(next.consent).catch(() => {});
      if (active(visit)) status.textContent = 'The review changed. No request was sent.';
      return;
    }
    consent = next;
    const display = measureWorkspaceFocus(content);
    review(content, next);
    const send = button('Search with Panta', () => {
      if (!active(visit) || next !== consent || !body.contains(trigger)) return;
      consent = undefined;
      const workplace = { physical_ch: 'physical', remote_ch_eligible: 'remote_eligible', multi_country_ch: 'multi_country' } as const;
      inspect({
        collection: next.collection, originalRead: next.consent,
        brief: { ...brief, location: brief.location ? workplace[brief.location] : null },
      }, undefined, next.consent);
    }, true);
    content.append(actions(send, button('Edit search', () => backToSearch(true))));
    status.textContent = 'Review ready. No request has been sent.';
    display?.();
  }

  function inspect(expected: Origin, owner?: HTMLButtonElement, sendConsent?: string) {
    const visit = ++generation;
    reading.dispose();
    closeChecks();
    library.hidden = true;
    detail.hidden = false;
    detail.replaceChildren();
    const title = heading(expected.brief.terms, detail);
    const filters = tag('p', parameters(expected.brief));
    const provenance = tag('div');
    const result = tag('section');
    const controls = tag('div', '', 'actions');
    const removal = tag('div', '', 'retained-removal');
    let destination: HTMLElement | undefined = owner;
    let consumed = false;

    function returnToShelf(restore: boolean, message = '') {
      if (!active(visit)) return;
      if (!owner) {
        backToSearch(false, restore);
        status.textContent = message;
        return;
      }
      ++generation;
      reading.dispose();
      retireDisplay();
      detail.hidden = true;
      host.append(status);
      detail.replaceChildren();
      library.hidden = false;
      showReceipts();
      offerChecks();
      status.textContent = message;
      if (restore) {
        const target = destination?.isConnected ? destination : shelfTitle;
        if (target?.isConnected) focusWorkspaceControl(target);
      }
    }
    const exit = owner ? button('Back to retained searches', () => returnToShelf(true)) : back();
    const section = tag('h3', 'Page 1 result');
    section.tabIndex = -1;
    detail.append(filters, provenance, actions(exit), section, status, result, controls, removal);
    focusWorkspaceControl(title);

    function purge(reference: RetainedRemovalReference) {
      consumed = true;
      suppressed.set(reference.collection, reference.originalRead);
      pendingRemovals.set(reference.operation, reference);
      const card = owner?.closest('.retained-summary');
      destination = card?.nextElementSibling?.querySelector('button') ?? shelfTitle;
      card?.remove();
      title.textContent = 'Retained search';
      section.hidden = true;
      filters.remove();
      provenance.replaceChildren();
      result.replaceChildren();
      controls.replaceChildren();
    }

    // Only deliberate Open may issue row operations. Checking the first request
    // after consent is always passive, even if Confirm lost its reply.
    let pending = false;
    let held = false;
    let writing = false;
    async function check(source?: HTMLButtonElement, deliberate = false) {
      if (!active(visit) || pending || held || writing || consumed) return;
      pending = true;
      retireDisplay();
      for (const control of controls.querySelectorAll('button')) control.setAttribute('aria-disabled', 'true');
      const read = reading.begin(source);
      status.textContent = deliberate ? 'Opening this retained search…' : 'Checking page 1 on this device…';
      const next = tag('div');
      let summary: string;
      let stamp: HTMLElement | undefined;
      let complete = false;
      let verified = false;
      let page: RetainedDisplay | undefined;
      let install: (() => void) | undefined;
      const selection = { collection: expected.collection, originalRead: expected.originalRead };
      try {
        const api = deliberate ? rowActions : undefined;
        if (api) page = await api.display(selection);
        const first = page ?? await requests.open(selection);
        if (!active(visit)) {
          if (api && page) void api.dismiss(page.display).catch(() => {});
          return;
        }
        if (!sameOriginal(expected, first.header)) throw new Error('Different retained search');
        stamp = identity(first.header);
        complete = first.result.status === 'page';
        if (api && page) {
          const opened = page;
          let decision: { dispose(): void } | undefined;
          leaveDisplay = () => {
            decision?.dispose();
            if (!consumed) void api.dismiss(opened.display).catch(() => {});
          };
          function disableChecks(value: boolean) {
            for (const control of controls.querySelectorAll('button')) {
              if (value) control.setAttribute('aria-disabled', 'true');
              else control.removeAttribute('aria-disabled');
            }
          }
          const choices = retainedListingActions({
            api, page: opened, button, status, refresh, active: () => active(visit) && !consumed,
            busy(value) {
              writing = value;
              disableChecks(value);
              const trigger = removal.querySelector('button');
              if (value) trigger?.setAttribute('aria-disabled', 'true');
              else trigger?.removeAttribute('aria-disabled');
            },
          });
          if (opened.actions.length) next.append(tag('p',
            'Check saved items on this device to see the result of a save, even after you forget the search.', 'supporting'));
          summary = outcome(next, first.result, choices.add);
          install = () => {
            decision = mountRetainedRemoval(removal, {
              api, page: opened, status, goalTitle, filters: parameters(expected.brief),
              active: () => active(visit), purge,
              hold(value) {
                held = value;
                choices.hold(value);
                disableChecks(value);
              },
              removed(reference, _initiator, restore) {
                pendingRemovals.delete(reference.operation);
                returnToShelf(restore, 'Retained search removed.');
              },
            });
          };
        } else {
          summary = outcome(next, first.result);
        }
        verified = true;
      } catch {
        if (!active(visit)) return;
        if (page && rowActions) {
          if (leaveDisplay) retireDisplay();
          else void rowActions.dismiss(page.display).catch(() => {});
        }
        summary = 'Kareero could not verify the page 1 result.';
        next.replaceChildren(tag('p', deliberate
          ? 'Go back to review the retained searches for this goal.'
          : 'Check this original search again on this device. Checking does not contact Panta.'));
      }
      pending = false;
      function show() {
        if (!active(visit)) return;
        if (stamp && !provenance.childElementCount) provenance.append(stamp);
        result.replaceChildren(next);
        controls.replaceChildren();
        if (!complete && (!deliberate || verified))
          controls.append(button('Check page 1 result', action => void check(action)));
        if (verified && !deliberate && rowActions)
          controls.append(button('Open retained search', action => void check(action, true)));
        if (verified) install?.();
        status.textContent = expected.brief.terms + ' · Search ' + expected.collection + ' · ' + summary;
      }
      const selected = doc.getSelection();
      if (selected && !selected.isCollapsed && selected.containsNode(result, true)) {
        const reveal = button('Show checked result', () => {
          show();
          focusWorkspaceControl(section);
        });
        read.update(() => {
          controls.replaceChildren(reveal);
          status.textContent = 'Page 1 check complete. Your selection stays in place.';
        });
        read.finish(reveal);
      } else {
        read.update(show);
        read.finish(section);
      }
    }

    async function confirmAndCheck(key: string) {
      status.textContent = 'Requesting page 1 from Panta…';
      try {
        await requests.confirm(key);
      } catch {
        // A missing response cannot authorize another request. Inspect only the original read.
      }
      if (active(visit)) await check();
    }
    if (sendConsent) void confirmAndCheck(sendConsent);
    else void check(undefined, !!owner && !!rowActions);
  }

  return {
    optIn, shelf,
    reset() {
      ++historyVersion;
      restoreChoice = undefined;
      reset();
    },
    dispose() {
      live = false;
      ++historyVersion;
      reset();
      restoreChoice = undefined;
    },
  };
}
