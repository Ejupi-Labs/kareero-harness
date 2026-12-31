import { rowPacketNavigation, samePublication, sameSelection, type PacketPublication, type PantaPacketRow, type RowPacketMount } from './campaign-packet-row';
import type { PacketSelection } from './campaign-document-packet';
import { appendPriorApplicationSummaries, type ApplicantReport, type SelectedHistoryPosting } from './prior-application-history';
import { invoke } from '@tauri-apps/api/core';
import { createVacancyCheckAdapter, mountVacancyCheck, type VacancyCheck, type VacancyCheckAdapter } from './vacancy-check';
import { assessmentEvidence, type Citation, type Requirement } from './assessment-evidence';
import { isGoalId } from './local-goals';
import { channelLabels, samePosting, type PersonalHistorySummary } from './prior-application-history-page';
import { savedSourceReads } from './saved-opportunities';
import { focusWithoutMovingReadingPosition, revealWorkspaceControl } from './workspace-focus';
import './vacancy-search.css';

type Disposition = 'eligible' | 'adoption_review' | 'needs_review' | 'skipped' | 'historical';
type ShortlistEntry = {
  assessmentId: string;
  campaignId?: string;
  title: string | null;
  location: string | null;
  sourceHost: string | null;
  organization?: string | null;
  sourceUrl?: string;
  currentPosting?: { organization: string | null; sourceUrl: string };
  priorApplicationReports?: ApplicantReport[];
  disposition: Disposition;
  rank: number;
  findings: Requirement[];
  holds: string[];
  unresolvedCitations: Citation[];
  sourceCheck?: VacancyCheck;
};

export type CampaignShortlist = {
  goalId: string;
  eligible: ShortlistEntry[];
  otherDecisions: ShortlistEntry[];
  retainedPanta?: { unavailable: boolean; rows: RetainedPantaRow[] };
};

type RetainedPantaRow = {
  contextId: string; assessmentId: string; selection: PacketSelection; eligible: boolean;
  observation: PacketPublication & { title: string; organization: string | null; location: string | null };
};

export type ReadCampaignShortlist = (goalId: string, includeRetainedPanta?: boolean) => Promise<CampaignShortlist>;

const readLocalShortlist: ReadCampaignShortlist = (goalId, includeRetainedPanta) =>
  invoke<CampaignShortlist>('list_goal_campaign_shortlist', includeRetainedPanta ? { goalId, includeRetainedPanta } : { goalId });

let nextCaption = 0;

const dispositionLabel: Record<Disposition, string> = {
  eligible: 'Eligible',
  adoption_review: 'Evaluation complete · adoption requires approval',
  needs_review: 'Needs review',
  skipped: 'Skipped',
  historical: 'Historical',
};

export function mountCampaignShortlist(
  host: HTMLElement,
  goalId: string,
  read: ReadCampaignShortlist = readLocalShortlist,
  openPacket?: RowPacketMount,
  includeRetainedPanta = false,
  history?: { goalTitle: string; returnTo?: SelectedHistoryPosting; open(posting: SelectedHistoryPosting): void;
    takeReturnedSummary?(): Promise<PersonalHistorySummary | null | undefined> },
  vacancyCheck: VacancyCheckAdapter = createVacancyCheckAdapter(),
) {
  const document = host.ownerDocument;
  const region = host.ownerDocument.createElement('section');
  region.className = 'campaign-shortlist vacancy-search vacancy-assessment';
  region.setAttribute('aria-label', 'Campaign shortlist');
  region.dataset.focusContext = '';
  let live = true;
  let personalCue: { action: HTMLButtonElement; result: HTMLElement } | undefined;
  const mountPacket: RowPacketMount | undefined = openPacket && ((panel, row, back) => {
    clearPersonalHistory();
    return openPacket(panel, row, back);
  });
  const navigation = rowPacketNavigation(host, region, mountPacket, (row, ownedFocus) => {
    if (!('contextId' in row)) return false;
    if (ownedFocus) focusWithoutMovingReadingPosition(heading);
    void load(ownedFocus ? row : undefined);
    return true;
  });

  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, className?: string) {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  }

  const status = element('p', '', 'supporting');
  status.setAttribute('role', 'status');
  const content = element('div');
  const heading = element('h2', 'Campaign shortlist');
  heading.tabIndex = -1;
  heading.dataset.focus = 'campaign-shortlist-heading';
  region.append(heading, status, content);
  const listHeading = heading;
  // Outside the rows, so that an answer is still heard when they are redrawn.
  const answer = element('p', '', 'visually-hidden');
  answer.setAttribute('role', 'status');
  region.append(answer);
  // Kept across redraws, so that each row keeps its own answer and running check.
  const checks = new Map<string, ReturnType<typeof mountVacancyCheck>>();
  const listed = new Map<string, boolean>();
  host.replaceChildren(region);

  const { evidence, requirementRow } = assessmentEvidence(document);
  const historyControls = new WeakMap<ShortlistEntry, { posting: SelectedHistoryPosting; action: HTMLButtonElement }>();

  function historyAction(saved: CampaignShortlist, expected: SelectedHistoryPosting) {
    const matches = [...saved.eligible, ...saved.otherDecisions].filter(row =>
      row.campaignId === expected.campaignId && row.assessmentId === expected.assessmentId);
    if (matches.length !== 1) return;
    const match = historyControls.get(matches[0]);
    if (match && samePosting(match.posting.reference, expected.reference)) return match.action;
  }

  function clearPersonalHistory() {
    if (!personalCue) return;
    const { action, result } = personalCue;
    personalCue = undefined;
    const descriptions = action.getAttribute('aria-describedby')?.split(/\s+/).filter(id => id && id !== result.id);
    if (descriptions?.length) action.setAttribute('aria-describedby', descriptions.join(' '));
    else action.removeAttribute('aria-describedby');
    result.remove();
  }

  function showPersonalHistory(action: HTMLButtonElement, assessmentId: string, summary: PersonalHistorySummary | null) {
    const result = element('div', undefined, 'personal-history-summary');
    result.id = 'campaign-personal-history-' + assessmentId;
    result.dataset.focusIdentity = '';
    if (summary === null) {
      result.append(element('p', 'Personal history unavailable'));
    } else {
      if (summary.latest) {
        const line = element('p');
        line.append(element('strong', 'Reported by you'),
          ' · ' + channelLabels[summary.latest.reportedChannel] + ' · ' + (summary.latest.applicationDate ?? 'Unknown'));
        const additional = summary.activeCount - 1;
        if (additional > 0) line.append(' · ' + additional + (additional === 1 ? ' more current report' : ' more current reports'));
        result.append(line);
      }
      if (summary.withdrawnCount > 0) {
        result.append(element('p', summary.withdrawnCount + (summary.withdrawnCount === 1 ? ' withdrawn report' : ' withdrawn reports')));
      }
      if (summary.unsettled) result.append(element('p', 'Check the save or change in Application history.'));
      if (!summary.activeCount && !summary.withdrawnCount && !summary.unsettled) {
        result.append(element('p', 'No personal reports recorded'));
      }
    }
    // Above the row of actions, so the summary does not split the buttons.
    (action.closest('.shortlist-actions') ?? action).before(result);
    action.setAttribute('aria-describedby', [action.getAttribute('aria-describedby'), result.id].filter(Boolean).join(' '));
    personalCue = { action, result };
  }

  function posting(entry: ShortlistEntry, heading: 'h3' | 'h4') {
    const row = element('li', undefined, 'vacancy-item');
    row.dataset.focusContext = '';
    row.dataset.assessmentId = entry.assessmentId;
    const source = entry.sourceUrl ? entry : entry.disposition === 'eligible' ? entry.currentPosting : undefined;
    const context = source
      ? [history?.goalTitle, source.organization ?? 'Employer unknown', source.sourceUrl].filter(Boolean).join(' · ')
      : undefined;
    const location = [entry.location, source ? null : entry.sourceHost].filter(Boolean).join(' · ');
    const summary = element('p', dispositionLabel[entry.disposition], 'supporting');
    if (entry.disposition === 'eligible' && entry.rank > 0) {
      summary.append(' · ', entry.rank + (entry.rank === 1 ? ' preferred match' : ' preferred matches'));
    }
    row.append(element(heading, entry.title ?? 'Earlier verified vacancy'), summary);
    if (location) row.append(element('p', location, 'supporting'));
    const details = element('details', undefined, 'vacancy-evidence');
    const gaps = entry.findings.filter(item => item.finding.outcome !== 'match').length;
    details.append(element('summary', 'Requirements and evidence' + (gaps ? ' · ' + gaps + (gaps === 1 ? ' gap or unknown' : ' gaps or unknowns') : '')));
    const findings = element('ul', undefined, 'shortlist-findings');
    const detailHeading = heading === 'h3' ? 'h4' : 'h5';
    findings.append(...entry.findings.map(requirement => requirementRow(requirement, detailHeading)));
    details.append(...entry.holds.map(reason => element('p', reason)), findings);
    if (entry.unresolvedCitations.length) {
      details.append(
        element(detailHeading, 'Unresolved evidence'),
        ...entry.unresolvedCitations.map(evidence),
      );
    }
    const actions = element('div', undefined, 'actions shortlist-actions');
    const caption = context ? element('p', context, 'supporting shortlist-source') : undefined;
    if (caption) {
      caption.dataset.focusIdentity = '';
      row.append(caption);
    }
    if (entry.campaignId && (entry.disposition === 'eligible' || entry.disposition === 'adoption_review')) {
      const ready = entry.disposition === 'eligible';
      const open = navigation.button({ goalId, campaignId: entry.campaignId, assessmentId: entry.assessmentId },
        ready ? 'Prepare application' : 'Review adoption');
      if (open) {
        if (ready) open.classList.replace('button-secondary', 'button-primary');
        if (caption) {
          caption.id = 'shortlist-source-' + ++nextCaption;
          open.setAttribute('aria-describedby', caption.id);
        }
        actions.append(open);
      }
    }
    // A verified current posting can explain a selection without identifying a prior application.
    if (history && entry.title && entry.sourceUrl && isGoalId(entry.campaignId) && isGoalId(entry.assessmentId)) {
      const reference = { goalTitle: history.goalTitle, title: entry.title, organization: entry.organization ?? null, sourceUrl: entry.sourceUrl };
      const action = element('button', 'Application history', 'button button-secondary');
      action.type = 'button';
      action.setAttribute('aria-label', ['Application history', reference.title, context].join(' · '));
      const posting = { campaignId: entry.campaignId, assessmentId: entry.assessmentId, reference };
      historyControls.set(entry, { posting, action });
      action.addEventListener('click', () => { if (live && region.contains(action)) history.open(posting); });
      actions.append(action);
      row.append(actions);
      appendPriorApplicationSummaries(row, entry.priorApplicationReports, detailHeading);
    } else if (actions.childElementCount) row.append(actions);
    if (entry.campaignId && entry.sourceCheck) {
      const reference = { campaignId: entry.campaignId, assessmentId: entry.assessmentId };
      const key = entry.campaignId + '/' + entry.assessmentId;
      const title = entry.title ?? 'Earlier verified vacancy';
      listed.set(key, entry.disposition === 'eligible');
      let shown = checks.get(key);
      if (shown) shown.update(entry.sourceCheck);
      else {
        shown = mountVacancyCheck(document, reference, {
          adapter: vacancyCheck,
          initial: entry.sourceCheck,
          label: [title, source?.organization, entry.sourceCheck.sourceUrl].filter(Boolean).join(' · '),
          announce: text => { answer.textContent = text && title + ': ' + text; },
          // A posting which changed, closed or came back belongs in another part of the list.
          onResult: (check, focused) => {
            const eligible = listed.get(key);
            // An eligible row which a newer read replaced is out of date too.
            if (!live || ((check.found === 'unchanged') === eligible && !(check.replaced && eligible))) return;
            // Someone who has moved on keeps their place and what they type there.
            if (focused) listHeading.focus();
            void load();
          },
        });
        checks.set(key, shown);
      }
      row.append(shown.element);
    }
    row.append(details);
    return row;
  }

  function pantaPosting(entry: RetainedPantaRow) {
    const row = element('li', undefined, 'vacancy-item');
    row.dataset.focusContext = '';
    const { observation, selection, contextId, assessmentId } = entry;
    const { title, organization, location, identity } = observation;
    const source = [organization, location, `Panta · ${identity.authority} / ${identity.tenant} / ${identity.postingId}`]
      .filter(Boolean).join(' · ');
    row.append(element('h4', title), element('p', source, 'supporting'));
    if (entry.eligible && selection.goalId === goalId) {
      const open = navigation.button({ sourceKind: 'panta_local', goalId, contextId, assessmentId, observation, selection },
        'Prepare application', `Prepare application · ${title} · ${source}`);
      if (open) row.append(open);
    } else {
      row.append(element('p', 'This saved vacancy cannot be confirmed for editing. Earlier reviews are available in Document review history.'));
    }
    return row;
  }

  function retryControl() {
    const retry = element('button', 'Check saved shortlist again', 'button button-secondary');
    retry.type = 'button';
    retry.addEventListener('click', () => {
      if (!live || !region.isConnected || !host.contains(region) || !content.contains(retry)) return;
      if (document.activeElement === retry) heading.focus();
      void load();
    }, { once: true });
    return retry;
  }

  function showDecisions(saved: CampaignShortlist, returningTo?: PantaPacketRow) {
    let target: HTMLButtonElement | undefined;
    const panta = includeRetainedPanta ? saved.retainedPanta : undefined;
    const pantaRows = panta?.rows.filter(entry => entry?.selection?.goalId === goalId &&
      isGoalId(entry.contextId) && isGoalId(entry.assessmentId) && isGoalId(entry.observation?.verificationId) &&
      !!entry.observation.identity) ?? [];
    if (saved.eligible.length === 0 && !pantaRows.some(row => row.eligible)) {
      status.textContent = saved.otherDecisions.length || pantaRows.length
        ? 'No current eligible vacancies. Open the saved decisions to see why.'
        : 'Verified vacancies appear here after Kareero assesses them for this goal.';
    } else status.textContent = '';
    if (saved.eligible.length) {
      status.textContent = '';
      const ranked = element('ol', undefined, 'shortlist-postings');
      ranked.setAttribute('role', 'list');
      ranked.setAttribute('aria-label', 'Eligible vacancies in ranked order');
      ranked.append(...saved.eligible.map(entry => posting(entry, 'h3')));
      content.append(ranked);
    }
    if (saved.otherDecisions.length) {
      const other = element('section', undefined, 'vacancy-shelf');
      const list = element('ul', undefined, 'shortlist-postings');
      list.append(...saved.otherDecisions.map(entry => posting(entry, 'h4')));
      other.append(element('h3', 'Other decisions'), list);
      content.append(other);
    }
    if (pantaRows.length) {
      const retained = element('section', undefined, 'vacancy-shelf');
      const list = element('ul', undefined, 'shortlist-postings');
      list.append(...pantaRows.map(pantaPosting));
      retained.append(element('h3', 'Assessed vacancies from Panta'), list);
      content.append(retained);
      if (returningTo) {
        const index = pantaRows.findIndex(row => row.contextId === returningTo.contextId &&
          row.assessmentId === returningTo.assessmentId && sameSelection(row.selection, returningTo.selection) &&
          samePublication(row.observation, returningTo.observation));
        target = list.children.item(index)?.querySelector('button') ?? undefined;
      }
    }
    if (panta?.unavailable || (panta && panta.rows.length !== pantaRows.length)) {
      status.textContent = 'Some vacancy assessments from Panta are unavailable. Check the saved shortlist again.';
    }
    if (panta?.unavailable || panta?.rows.length) {
      content.append(retryControl());
    }
    return target;
  }

  // What a person had open or focused in the rows, held until they are drawn again.
  const controls = 'button, summary, a[href]';
  const rowOf = (node: Element) => node.closest<HTMLElement>('li[data-assessment-id]');
  const controlKey = (control: Element) => control.tagName + ' ' + (control.tagName === 'SUMMARY' ? '' : control.textContent);
  let held: { row?: string; control: string } | undefined;
  let opened: Array<string | undefined> = [];
  function holdPlace() {
    const active = document.activeElement;
    if (active && content.contains(active)) held = { row: rowOf(active)?.dataset.assessmentId, control: controlKey(active) };
    else if (active && active !== document.body) held = undefined;
    if (content.querySelector('li')) {
      opened = [...content.querySelectorAll('details[open]')].map(details => rowOf(details)?.dataset.assessmentId);
    }
  }
  function returnPlace() {
    const rows = [...content.querySelectorAll<HTMLElement>('li[data-assessment-id]')];
    for (const row of rows) {
      const details = row.querySelector('details');
      if (details && opened.includes(row.dataset.assessmentId)) details.open = true;
    }
    const place = held;
    held = undefined;
    opened = [];
    // Someone who has since moved elsewhere keeps their place.
    if (!place || (document.activeElement && document.activeElement !== document.body)) return;
    const row = rows.find(item => item.dataset.assessmentId === place.row);
    const target = [...row?.querySelectorAll<HTMLElement>(controls) ?? []]
      .find(control => !control.hidden && controlKey(control) === place.control);
    focusWithoutMovingReadingPosition(target ?? heading);
  }

  const reads = savedSourceReads(region);
  let reading = 0;
  async function load(returningTo?: PantaPacketRow, fromHistory?: SelectedHistoryPosting) {
    const sequence = ++reading;
    const handback = fromHistory ? history?.takeReturnedSummary?.().catch(() => undefined) : undefined;
    const position = reads.begin(returningTo || fromHistory ? heading : undefined);
    position.update(() => {
      holdPlace();
      clearPersonalHistory();
      status.textContent = includeRetainedPanta ? 'Opening saved vacancy assessments…' : 'Opening saved campaign assessments…';
      content.replaceChildren();
      region.setAttribute('aria-busy', 'true');
      // Reveal the waiting heading before the read records where the person started.
      if (returningTo && document.activeElement === heading) revealWorkspaceControl(heading, region);
    });
    let target: HTMLButtonElement | undefined;
    try {
      const saved = await (includeRetainedPanta ? read(goalId, true) : read(goalId));
      if (!live || sequence !== reading) return;
      if (saved.goalId !== goalId) throw new Error('Different goal');
      const summary = handback && await handback;
      if (!live || sequence !== reading) return;
      position.update(() => {
        target = showDecisions(saved, returningTo);
        returnPlace();
        if (fromHistory) {
          target = historyAction(saved, fromHistory);
          if (target?.isConnected && host.contains(region) && summary !== undefined && (summary === null || (summary.goalId === goalId
            && summary.campaignId === fromHistory.campaignId && summary.assessmentId === fromHistory.assessmentId
            && samePosting(summary.posting, fromHistory.reference)))) showPersonalHistory(target, fromHistory.assessmentId, summary);
        }
        region.removeAttribute('aria-busy');
      });
    } catch {
      if (!live || sequence !== reading) return;
      position.update(() => {
        status.textContent = 'Kareero could not open the saved shortlist.';
        content.replaceChildren(retryControl());
        returnPlace();
        region.removeAttribute('aria-busy');
      });
    } finally {
      position.finish(target);
    }
  }

  const fromHistory = history?.returnTo;
  // The goal puts focus on the waiting heading at the end of its synchronous render.
  // Take ownership only then, so later reading or navigation cancels the return.
  if (fromHistory) queueMicrotask(() => { if (live) void load(undefined, fromHistory); });
  else void load();
  return { dispose() { live = false; clearPersonalHistory(); reads.dispose(); navigation.dispose(); } };
}
