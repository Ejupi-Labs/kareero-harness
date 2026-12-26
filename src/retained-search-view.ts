import type { RetainedHeader } from './retained-search-entry';
import type { RetainedReview, RetainedSearchRequests, RetainedSelection } from './retained-search-requests';
import { retainedEvidence } from './retained-search-evidence';
import { briefFields, sameFields, type VacancyBrief } from './vacancy-reads';
import { focusWorkspaceControl, measureWorkspaceFocus } from './workspace-focus';
import { savedSourceReads } from './saved-opportunities';
import './retained-search.css';

export type RetainedSearchMount = { goalTitle: string; requests: RetainedSearchRequests };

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
  { requests, goalTitle }: RetainedSearchMount, labels: Parameters<typeof retainedEvidence>[1], references?: HTMLElement) {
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
    if (surface.contains(status)) host.append(status);
    library.replaceChildren();
    detail.replaceChildren();
    surface.hidden = true;
    body.hidden = false;
    if (references && referencesWereVisible) references.hidden = false;
    referencesWereVisible = false;
    origin = undefined;
  }
  function backToSearch(edit = false) {
    const trigger = origin;
    const dismissed = !!consent;
    reset();
    if (!edit && trigger?.type === 'submit') restoreChoice?.();
    status.textContent = dismissed && !edit ? 'Review dismissed. No request was sent.' : '';
    if (trigger?.isConnected && !trigger.closest('[hidden]')) focusWorkspaceControl(trigger);
  }
  function back() {
    return button('Back to search', () => backToSearch());
  }

  function optIn(parent: HTMLElement) {
    const choice = tag('div', '', 'retained-choice');
    const label = tag('label', '', 'vacancy-check');
    const input = tag('input');
    input.type = 'checkbox';
    input.name = 'retain';
    input.disabled = true;
    const explanation = tag('p', '', 'supporting');
    explanation.id = 'retain-search-policy';
    input.setAttribute('aria-describedby', explanation.id);
    label.append(input, 'Keep this search on this device');
    choice.append(label, explanation);
    parent.append(choice);
    let allowed = false;
    function inspect() {
      const current = ++historyVersion;
      allowed = false;
      input.checked = false;
      input.disabled = true;
      label.hidden = true;
      explanation.textContent = 'Checking whether searches can be kept on this device…';
      const settle = (kind?: History) => {
        if (!live || current !== historyVersion || !host.contains(choice)) return;
        const preserve = measureWorkspaceFocus(choice);
        allowed = kind === 'fresh' || kind === 'protected';
        label.hidden = !allowed;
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

  async function list(source: HTMLButtonElement) {
    const visit = begin(source);
    library.hidden = false;
    detail.hidden = true;
    const title = heading('Retained Panta searches', library);
    const rows = tag('div', '', 'retained-list');
    const loading = tag('p', 'Checking this goal on your device…');
    rows.append(loading);
    library.append(actions(back()), rows);
    focusWorkspaceControl(title);
    try {
      const records = await requests.list();
      if (!active(visit)) return;
      const preserve = measureWorkspaceFocus(rows);
      rows.replaceChildren();
      if (records.length === 0) rows.append(tag('p', 'No searches kept for this goal yet.'));
      for (const record of records) {
        const card = tag('article', '', 'retained-summary');
        const open = button('Open search', owner => inspect(record, owner));
        open.setAttribute('aria-label', 'Open search for ' + record.brief.terms + ' · ' + record.collection);
        const info = tag('div');
        info.append(tag('h3', record.brief.terms), tag('p', parameters(record.brief)), identity(record));
        card.append(info, open);
        rows.append(card);
      }
      preserve?.();
      status.textContent = records.length === 1 ? 'One retained search.' : records.length + ' retained searches.';
    } catch {
      if (!active(visit)) return;
      rows.replaceChildren(tag('p', 'Kareero could not check the retained searches for this goal.'));
      status.textContent = 'Retained searches unavailable.';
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
    library.hidden = true;
    detail.hidden = false;
    detail.replaceChildren();
    const title = heading(expected.brief.terms, detail);
    const provenance = tag('div');
    const result = tag('section');
    const controls = tag('div', '', 'actions');
    const exit = owner ? button('Back to retained searches', () => {
      if (!active(visit) || !library.contains(owner)) return;
      ++generation;
      reading.dispose();
      detail.hidden = true;
      host.append(status);
      detail.replaceChildren();
      library.hidden = false;
      status.textContent = '';
      focusWorkspaceControl(owner);
    }) : back();
    const section = tag('h3', 'Page 1 result');
    section.tabIndex = -1;
    detail.append(tag('p', parameters(expected.brief)), provenance, actions(exit), section, status, result, controls);
    focusWorkspaceControl(title);

    // Check stays on this selection. No acknowledgement, including "settled", is a page.
    let pending = false;
    async function check(source?: HTMLButtonElement) {
      if (!active(visit) || pending) return;
      pending = true;
      source?.setAttribute('aria-disabled', 'true');
      const read = reading.begin(source);
      status.textContent = 'Checking page 1 on this device…';
      const next = tag('div');
      let summary: string;
      let stamp: HTMLElement | undefined;
      let complete = false;
      try {
        const { header, result: reply } = await requests.open({
          collection: expected.collection, originalRead: expected.originalRead,
        });
        if (!active(visit)) return;
        if (!sameOriginal(expected, header)) throw new Error('Different retained search');
        stamp = identity(header);
        summary = outcome(next, reply);
        complete = reply.status === 'page';
      } catch {
        if (!active(visit)) return;
        summary = 'Kareero could not verify the page 1 result.';
        next.append(tag('p', 'Check this original search again on this device. Checking does not contact Panta.'));
      }
      pending = false;
      function show() {
        if (!active(visit)) return;
        if (stamp && !provenance.childElementCount) provenance.append(stamp);
        result.replaceChildren(next);
        controls.replaceChildren();
        if (!complete) controls.append(button('Check page 1 result', action => void check(action)));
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
    else void check();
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
