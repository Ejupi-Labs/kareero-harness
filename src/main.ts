import './styles.css';
import { createConnectionSettings, createNativeConnectionSettingsService } from './connection-settings';
import { createPortalCredentialSettings } from './portal-credentials';
import { createNativeConnectionStatusReader } from './local-connection-status';
import { createNativeConnectionActions } from './native-connection-actions';
import { mountAgentSession, type AgentView } from './agent-session';
import { createAgentAdapter, createAgentChoices, type AgentAction, type AgentAdapter, type ReadAgentChoices } from './local-agent-session';
import { createOnlineDiscovery, type OnlineDiscovery } from './local-online-discovery';
import { mountOnlineDiscovery } from './online-discovery';
import { mountApplicationPacket } from './application-packet';
import { samePublication, sameSelection, type PacketEntryTarget } from './campaign-packet-row';
import { mountGoalMaterialHistory } from './goal-material-history';
import { mountCampaignPacketPicker } from './campaign-packet-picker';
import { mountCampaignGmailMandate } from './campaign-gmail-mandate';
import type { PacketReceipt } from './campaign-document-packet';
import { mountApplicationDelivery, type ApplicationDelivery } from './application-delivery';
import { mountCompanionSetup, type CompanionSetup } from './companion-setup';
import { createNativeCompanionSetup } from './native-companion-setup';
import { createNativeApplicationDelivery, createNativeApplicationReadiness } from './native-application-delivery';
import { mountVacancyAssessment } from './vacancy-assessment';
import { mountCampaignShortlist, type ReadCampaignShortlist } from './campaign-shortlist';
import { createApplicationFollowup } from './application-followup';
import { createApplicationFollowupAdapter, type ApplicationFollowupAdapter } from './local-application-followup';
import markUrl from './assets/kareero-mark.png';
import artworkNotice from './assets/NOTICE.md?raw';
import { mountEntrance } from './entrance';
import { mountGoalDraftReview } from './goal-draft-review';
import { createDraftAdapter, type DraftAdapter } from './local-goal-drafts';
import { createCareerProfile } from './career-profile';
import { createDirectionComparison } from './compare-directions';
import type { DirectionAdapter } from './local-directions';
import { createBrowserInbox, type BrowserInbox } from './browser-listings';
import { mountBrowserInbox, mountGoalBrowserListings } from './browser-inbox';
import { createManualListings, type ManualListings } from './local-manual-listings';
import { mountGoalManualListings, mountManualListings } from './manual-listings';
import { createGoalSearch } from './goal-search';
import type { SearchAdapter } from './local-search';
import { mountVacancySearch } from './vacancy-search';
import { mountLocalSearchSchedule } from './local-search-schedule';
import type { VacancyAdapter } from './vacancy-reads';
import type { ProfileAdapter } from './local-profile-facts';
import { createNativeCareerDocuments } from './native-career-documents';
import { createGoalAdapter, newGoalId, validateDraft, type Field, type Goal, type GoalAdapter, type GoalInput, type GoalSummary, type Invoke } from './local-goals';

type TodayRead = 'loading' | 'ready' | 'unavailable';
type DetailOrigin = 'recent' | 'confirmed' | 'saved' | 'earlier';
type Detail = { kind: 'detail'; id: string; origin: DetailOrigin; state: 'loading' | 'ready' | 'unavailable' | 'missing'; goal?: Goal };
type ListingRoute = { kind: 'inbox'; from: Detail | null } | { kind: 'listings'; from: Detail | null };
type AgentRoute = { kind: 'agent'; from: Detail; goal: Goal; view: AgentView };
type AgentTool = { kind: 'panta' } | { kind: 'browser-inbox' } | { kind: 'online-discovery' }
  | { kind: 'campaign-packet' } | { kind: 'gmail-approvals' } | { kind: 'assessment' | 'packet'; vacancyId: string };
type AgentToolRoute = { kind: 'agent-tool'; from: AgentRoute; tool: AgentTool };
type WorkRoute = { kind: 'goal-material-history'; from: Detail } | { kind: 'today' } | { kind: 'editor' } | { kind: 'profile' } | { kind: 'directions' } | { kind: 'goal-draft' } | ListingRoute | { kind: 'applications' } | Detail | AgentRoute | AgentToolRoute;
type SettingsRoute = ({ kind: 'settings' } | { kind: 'connections' } | { kind: 'portal-passwords' } | { kind: 'career-documents' } | { kind: 'browser-companion' })
  & { from: WorkRoute; focus: string | null; direct: boolean };
type Route = WorkRoute | SettingsRoute;
const isSettingsRoute = (route: Route): route is SettingsRoute =>
  route.kind === 'settings' || route.kind === 'connections' || route.kind === 'portal-passwords' || route.kind === 'career-documents' || route.kind === 'browser-companion';
type Mounted = { dispose(): void };
type Draft = {
  title: string;
  aim: string;
  id: string | null;
  attempt: GoalInput | null;
  uncertain: boolean;
  conflict: boolean;
  saving: boolean;
  saved: Goal | null;
  message: string;
  error: { field: 'title' | 'aim'; message: string } | null;
  discardPrompt: boolean;
};

type Options = {
  adapter?: GoalAdapter;
  profileAdapter?: ProfileAdapter;
  directionAdapter?: DirectionAdapter;
  draftAdapter?: DraftAdapter;
  searchAdapter?: SearchAdapter;
  vacancyAdapter?: VacancyAdapter;
  readCampaignShortlist?: ReadCampaignShortlist;
  inboxAdapter?: BrowserInbox;
  manualListingsAdapter?: ManualListings;
  applicationFollowupAdapter?: ApplicationFollowupAdapter;
  agentAdapter?: AgentAdapter;
  onlineDiscovery?: OnlineDiscovery;
  readAgentChoices?: ReadAgentChoices;
  connectionInvoke?: Invoke;
  careerDocumentsInvoke?: Invoke;
  applicationDelivery?: ApplicationDelivery;
  companionInvoke?: Invoke;
  companionSetup?: CompanionSetup;
  makeId?: () => string;
  entrance?: boolean;
};
type EarlierGoals = {
  state: 'closed' | 'loading' | 'ready' | 'unavailable';
  goals: GoalSummary[];
  nextGoalId: string | null;
};

function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (character) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[character]!);
}

function button(label: string, action: string, options: { secondary?: boolean; focus?: string; extra?: string } = {}): string {
  return `<button type="button" class="button ${options.secondary ? 'button-secondary' : 'button-primary'}" data-action="${action}" data-focus="${options.focus ?? action}" ${options.extra ?? ''}>${label}</button>`;
}

function earlierGoalFocus(id: string): string {
  return 'earlier-goal-' + id;
}

const savedDate = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' });

export function mountApp(root: HTMLElement, options: Options = {}): { dispose(): void } {
  const adapter = options.adapter ?? createGoalAdapter();
  const makeId = options.makeId ?? newGoalId;
  const agentAdapter = options.agentAdapter ?? createAgentAdapter();
  const onlineDiscovery = options.onlineDiscovery ?? createOnlineDiscovery();
  const readAgentChoices = options.readAgentChoices ?? createAgentChoices();
  const doc = root.ownerDocument;
  let materialHistory: Mounted | null = null;
  let route: Route = { kind: 'today' };
  let epoch = 0;
  let todaySequence = 0;
  let todayRead: TodayRead = 'loading';
  let todayRetryVisible = false;
  let todayInFlightEpoch: number | null = null;
  let earlierSequence = 0;
  let earlier: EarlierGoals = { state: 'closed', goals: [], nextGoalId: null };
  let refreshAfterToday = false;
  let recent: GoalSummary | null = null;
  let confirmed: Goal | null = null;
  let draft: Draft | null = null;
  let notice = '';
  let disposed = false;
  let restoringFocus = false;
  let focusVersion = 0;

  root.innerHTML = `<div class="app-shell"><header class="app-header"><div class="brand"><img src="${markUrl}" alt="" width="40" height="40"><span>Kareero</span></div><nav class="workspace-nav" aria-label="Workspace"><button type="button" class="nav-current" data-action="today" data-focus="nav-today" aria-current="page">Today</button><button type="button" class="nav-link" data-action="settings" data-focus="nav-settings">Settings</button></nav></header><div class="workspace"><main id="main-content" class="content"></main><div class="entrance" aria-hidden="true"></div></div><footer class="app-footer"><details><summary>Artwork notice</summary><p>${escapeHtml(artworkNotice.replace(/^# Kareero artwork\s*/, ''))}</p></details></footer></div>`;
  const shell = root.querySelector<HTMLElement>('.app-shell')!;
  const content = root.querySelector<HTMLElement>('#main-content')!;
  const todayNav = shell.querySelector<HTMLButtonElement>('[data-action="today"]')!;
  const settingsNav = shell.querySelector<HTMLButtonElement>('[data-action="settings"]')!;
  const live = doc.createElement('div');
  live.className = 'visually-hidden';
  live.setAttribute('role', 'status');
  live.setAttribute('aria-live', 'polite');
  live.setAttribute('aria-atomic', 'true');
  root.append(live);
  const stopEntrance = options.entrance === false ? () => {} : mountEntrance(root.querySelector<HTMLElement>('.entrance')!, doc.defaultView ?? window);
  const profile = createCareerProfile({ adapter: options.profileAdapter, makeId, onBack: () => goToday('profile'), announce });
  const search = createGoalSearch({ adapter: options.searchAdapter, makeId, announce });
  let profileMounted = false;
  const directions = createDirectionComparison({
    api: options.directionAdapter, profile: options.profileAdapter, makeId,
    today: () => showToday('directions'),
    careerProfile: () => { epoch++; route = {kind: 'profile'}; render(); },
  });
  let directionsMounted = false;
  const draftRequest = {requestId: null as string | null};
  let draftReview: ReturnType<typeof mountGoalDraftReview> | null = null;
  let mountedSearchGoal: string | null = null;
  let leavingGoal = false;
  let vacancies: ReturnType<typeof mountVacancySearch> | null = null;
  let campaignShortlist: Mounted | null = null;
  let schedule: ReturnType<typeof mountLocalSearchSchedule> | null = null;
  const inboxApi = options.inboxAdapter ?? createBrowserInbox();
  const manualApi = options.manualListingsAdapter ?? createManualListings();
  let inbox: ReturnType<typeof mountBrowserInbox> | null = null;
  let manualListings: ReturnType<typeof mountManualListings> | null = null;
  let goalManualListings: ReturnType<typeof mountGoalManualListings> | null = null;
  const mountApplications = createApplicationFollowup(options.applicationFollowupAdapter ?? createApplicationFollowupAdapter(), makeId);
  let applications: Mounted | null = null;
  let agentSession: Mounted | null = null;
  let agentTool: Mounted | null = null;
  const connectionScreen = createConnectionSettings({
    service: createNativeConnectionSettingsService(
      createNativeConnectionStatusReader(options.connectionInvoke),
      createNativeConnectionActions(options.connectionInvoke),
    ),
    onBack: leaveConnections,
    announce,
    makeRequestId: makeId,
  });
  let connectionsMounted = false;
  let companionSettings: Mounted | null = null;
  const companionSetup = options.companionSetup ?? createNativeCompanionSetup(options.companionInvoke);
  const applicationDelivery = options.applicationDelivery
    ?? createNativeApplicationDelivery(createNativeApplicationReadiness(options.companionInvoke), options.companionInvoke);
  const portalScreen = createPortalCredentialSettings({
    onBack: () => {
      if (route.kind !== 'portal-passwords') return;
      route = { ...route, kind: 'settings' };
      render('open-portal-passwords');
    },
  });
  let portalMounted = false;
  const careerDocumentsScreen = createNativeCareerDocuments({
    call: options.careerDocumentsInvoke,
    announce,
    onBack: () => {
      if (route.kind !== 'career-documents') return;
      route = { ...route, kind: 'settings' };
      render('open-career-documents');
    },
  });
  let careerDocumentsMounted = false;
  let goalListings: ReturnType<typeof mountGoalBrowserListings> | null = null;

  function announce(message: string) {
    live.textContent = message;
  }

  function restoreFocus(key: string | null, selection?: [number | null, number | null]) {
    if (!key) return;
    const target = root.querySelector<HTMLElement>(`[data-focus="${key}"]`);
    restoringFocus = true;
    try { target?.focus(); } finally { restoringFocus = false; }
    if (selection && (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)) {
      if (selection[0] !== null && selection[1] !== null) target.setSelectionRange(selection[0], selection[1]);
    }
  }

  function discardControls(): string {
    if (!draft || draft.saving || draft.saved) return '';
    if (!draft.discardPrompt) return button('Discard draft', 'ask-discard', { secondary: true });
    return `<div class="discard-panel"><p>${draft.uncertain || draft.conflict ? 'An earlier save may already exist. Discarding clears this draft, not a saved goal.' : 'Discard the entries in this draft?'}</p><div class="actions">${button('Keep draft', 'keep-draft', { secondary: true })}${button('Discard draft', 'confirm-discard', { secondary: true })}</div></div>`;
  }

  function earlierGoalsMarkup(): string {
    if (!recent && !confirmed) return '';
    const expanded = earlier.state !== 'closed';
    const others = earlier.goals.filter((goal) => goal.id !== recent?.id);
    const nameCounts = new Map<string, number>();
    for (const { title } of earlier.goals) nameCounts.set(title, (nameCounts.get(title) ?? 0) + 1);
    const rows = earlier.goals.map((goal, index) => {
      if (goal.id === recent?.id) return '';
      const focus = earlierGoalFocus(goal.id);
      const context = (nameCounts.get(goal.title) ?? 0) > 1 ? ' · Saved goal ' + (index + 1) : '';
      return '<li>' + button('Open ' + escapeHtml(goal.title), 'open-earlier-goal', {
        secondary: true, focus, extra: 'data-goal-id="' + goal.id + '" aria-describedby="' + focus + '-context"',
      }) + '<p class="hint" id="' + focus + '-context">Saved <time datetime="' + goal.createdAt + '">' +
        escapeHtml(savedDate.format(new Date(goal.createdAt))) + ' UTC</time>' + context + '</p></li>';
    }).join('');
    const note = earlier.state === 'loading' ? '<p class="supporting">Checking earlier goals…</p>'
      : earlier.state === 'unavailable' ? '<div class="feedback"><p>Can’t check earlier goals right now.</p>' +
        button('Try checking earlier goals again', 'retry-earlier-goals', { secondary: true }) + '</div>'
      : expanded && !others.length && !earlier.nextGoalId ? '<p class="supporting">No earlier goals to open.</p>' : '';
    const more = earlier.state !== 'unavailable' && earlier.nextGoalId ? button('Show more goals', 'load-earlier-goals', {
      secondary: true, extra: earlier.state === 'loading' ? 'aria-disabled="true"' : '',
    }) : '';
    const toggle = button(expanded ? 'Hide earlier goals' : 'Find an earlier goal', 'toggle-earlier-goals', {
      secondary: true, extra: 'aria-expanded="' + expanded + '" aria-controls="earlier-goals"',
    });
    return '<div class="earlier-goals">' + toggle + '<div id="earlier-goals"' + (expanded ? '' : ' hidden') +
      (earlier.state === 'loading' ? ' aria-busy="true"' : '') + '>' +
      (rows ? '<ul aria-label="Earlier saved goals">' + rows + '</ul>' : '') + note + more + '</div></div>';
  }

  function todayMarkup(): string {
    const primary = draft
      ? button(draft.uncertain && !draft.conflict ? 'Resume and check draft' : 'Resume draft', 'resume', { focus: 'resume' })
      : button('Create a goal', 'create', { focus: 'create' });
    const draftNote = draft ? `<p class="supporting">Your draft is held while this app is open.${draft.uncertain ? ' Its save outcome still needs checking.' : ''}</p>${discardControls()}` : '';
    const readState = todayRead === 'loading'
      ? `<p class="supporting">Checking saved goals…</p>${todayRetryVisible ? button('Checking…', 'retry-today', { secondary: true, extra: 'aria-disabled="true"' }) : ''}`
      : todayRead === 'unavailable'
        ? `<div class="feedback"><p>Can’t check saved goals right now. Your saved work has not been changed.</p>${button('Try checking again', 'retry-today', { secondary: true })}</div>`
        : recent ? '' : confirmed ? '<p class="supporting">No recent goal was returned by the latest check.</p>' : '<p class="supporting">No saved goals yet.</p>';
    const known = recent ? `<article class="saved-goal"><div><p class="eyebrow">${todayRead === 'ready' ? 'Most recent goal' : 'Last confirmed in this session'}</p><h3>${escapeHtml(recent.title)}</h3></div>${button('Open goal', 'open-recent', { secondary: true, focus: 'open-recent' })}</article>` : '';
    const confirmedCard = confirmed && recent?.id !== confirmed.id ? `<article class="saved-goal"><div><p class="eyebrow">Confirmed goal</p><h3>${escapeHtml(confirmed.title)}</h3></div>${button('Open goal', 'open-confirmed', { secondary: true, focus: 'open-confirmed' })}</article>` : '';
    return `<section class="today-intro"><h1>Today</h1><p>Start with a direction. You can add detail when you are ready.</p><div class="actions">${primary}${button('Career profile', 'open-profile', { secondary: true })}${button('Review goal draft', 'open-goal-draft', { secondary: true })}</div>${draftNote}</section><section class="saved-section" aria-labelledby="saved-heading"><h2 id="saved-heading">Saved work</h2>${notice ? `<p class="success">${escapeHtml(notice)}</p>` : ''}${readState}${known}${confirmedCard}${earlierGoalsMarkup()}${button('Compare directions', 'compare-directions', { secondary: true })}${button('Listings', 'listings', { secondary: true })}${button('Browser inbox', 'browser-inbox', { secondary: true })}${button('Applications', 'applications', { secondary: true })}</section>`;
  }

  function editorMarkup(): string {
    if (!draft) return '';
    const locked = draft.saving || draft.uncertain || draft.conflict || !!draft.saved;
    const titleError = draft.error?.field === 'title' ? `<p id="title-error" class="field-error">${escapeHtml(draft.error.message)}</p>` : '';
    const aimError = draft.error?.field === 'aim' ? `<p id="aim-error" class="field-error">${escapeHtml(draft.error.message)}</p>` : '';
    const submitLabel = draft.saving ? 'Saving…' : draft.uncertain ? 'Check and try again' : draft.message ? 'Try saving again' : 'Save goal';
    const action = draft.saved
      ? button('Open goal', 'open-saved', { focus: 'open-saved' })
      : draft.conflict ? '' : `<button class="button button-primary" type="submit" data-focus="save" ${draft.saving ? 'aria-disabled="true"' : ''}>${submitLabel}</button>`;
    return `<section class="editor" aria-labelledby="editor-heading"><h1 id="editor-heading">Create a goal</h1><p class="intro">A title is enough to start. Your aim can come later.</p><form id="goal-form" novalidate><div class="field"><label for="goal-title">Goal title</label><p id="title-hint" class="hint">One line, up to 200 characters.</p><input id="goal-title" data-focus="title" name="title" type="text" aria-describedby="title-hint${titleError ? ' title-error' : ''}" ${titleError ? 'aria-invalid="true"' : ''} ${locked ? 'readonly' : ''}>${titleError}</div><div class="field"><label for="goal-aim">Aim <span class="optional">(optional)</span></label><p id="aim-hint" class="hint">Up to 2,000 characters. You can use more than one line.</p><textarea id="goal-aim" data-focus="aim" name="aim" rows="4" aria-describedby="aim-hint${aimError ? ' aim-error' : ''}" ${aimError ? 'aria-invalid="true"' : ''} ${locked ? 'readonly' : ''}></textarea>${aimError}</div>${draft.message ? `<div class="feedback ${draft.saved ? 'feedback-success' : ''}"><p>${escapeHtml(draft.message)}</p></div>` : ''}<p class="supporting">Draft text is held while this app is open. Saved goals are available after you return.</p><div class="actions form-actions">${action}${button('Back to Today', 'back-editor', { secondary: true, focus: 'back-editor' })}</div>${discardControls()}</form></section>`;
  }

  function detailMarkup(view: Detail): string {
    const back = button('Back to Today', 'back-detail', { secondary: true, focus: 'back-detail' });
    if (view.state === 'loading') return `<section class="detail"><h1 tabindex="-1" data-focus="detail-heading">Opening goal</h1><p class="supporting">Loading saved goal…</p>${back}</section>`;
    if (view.state !== 'ready' || !view.goal) return `<section class="detail"><h1 tabindex="-1" data-focus="detail-heading">Goal unavailable</h1><div class="feedback"><p>${view.state === 'missing' ? 'This goal could not be found. Your saved work has not been changed.' : 'Can’t open this goal right now. Your saved work has not been changed.'}</p>${button('Try opening again', 'retry-detail', { focus: 'retry-detail' })}</div>${back}</section>`;
    return `<section class="detail"><h1 tabindex="-1" data-focus="detail-heading">${escapeHtml(view.goal.title)}</h1><p class="supporting">Saved on this device</p><div class="detail-body"><h2>Aim</h2><p class="goal-aim">${view.goal.aim === null ? 'No aim added.' : escapeHtml(view.goal.aim)}</p></div><div class="actions agent-entry">${button('Open agent session', 'open-agent')}${button('Document review history', 'open-material-history', { secondary: true })}</div><div class="goal-search-host"></div>${back}</section>`;
  }

  function render(focus: string | null = null) {
    if (disposed) return;
    const searchGoal = route.kind === 'detail' && route.state === 'ready' ? route.goal ?? null : null;
    if (searchGoal && searchGoal.id === mountedSearchGoal) {
      restoreFocus(focus);
      return;
    }
    if (mountedSearchGoal) {
      campaignShortlist?.dispose();
      campaignShortlist = null;
      schedule?.dispose();
      schedule = null;
      vacancies?.dispose();
      vacancies = null;
      goalListings?.dispose();
      goalListings = null;
      goalManualListings?.dispose();
      goalManualListings = null;
      search.unmount();
      mountedSearchGoal = null;
    }
    if (route.kind !== 'today' && earlier.state === 'loading') {
      earlierSequence++;
      earlier.state = earlier.goals.length ? 'ready' : 'closed';
    }
    const active = doc.activeElement;
    let oldKey = active instanceof HTMLElement && content.contains(active) ? active.dataset.focus ?? null : null;
    const selection: [number | null, number | null] | undefined = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement ? [active.selectionStart, active.selectionEnd] : undefined;
    shell.dataset.route = route.kind;
    for (const [control, activePage] of [[todayNav, route.kind === 'today'], [settingsNav, isSettingsRoute(route)]] as const) {
      control.className = activePage ? 'nav-current' : 'nav-link';
      if (activePage) control.setAttribute('aria-current', 'page');
      else control.removeAttribute('aria-current');
    }
    if (agentSession && route.kind !== 'agent') { agentSession.dispose(); agentSession = null; }
    if (agentTool && route.kind !== 'agent-tool') { agentTool.dispose(); agentTool = null; }
    if (companionSettings && route.kind !== 'browser-companion') { companionSettings.dispose(); companionSettings = null; }
    if (connectionsMounted && route.kind !== 'connections') { connectionScreen.unmount(); connectionsMounted = false; }
    if (portalMounted && route.kind !== 'portal-passwords') { portalScreen.unmount(); portalMounted = false; }
    if (careerDocumentsMounted && route.kind !== 'career-documents') { careerDocumentsScreen.unmount(); careerDocumentsMounted = false; }
    if (directionsMounted && route.kind !== 'directions') { directions.unmount(); directionsMounted = false; }
    if (inbox && route.kind !== 'inbox') { inbox.dispose(); inbox = null; }
    if (manualListings && route.kind !== 'listings') { manualListings.dispose(); manualListings = null; }
    if (applications && route.kind !== 'applications') { applications.dispose(); applications = null; }
    if (route.kind !== 'goal-draft' && draftReview) {
      draftReview.dispose();
      draftReview = null;
    }
    if (profileMounted && route.kind !== 'profile') { profile.unmount(); profileMounted = false; }
    if (materialHistory && route.kind !== 'goal-material-history') { materialHistory.dispose(); materialHistory = null; }
    if (route.kind === 'goal-material-history') {
      const { from } = route;
      materialHistory ??= mountGoalMaterialHistory(content, from.id, () => {
        if (route.kind !== 'goal-material-history') return;
        route = from;
        render('open-material-history');
      }, options.careerDocumentsInvoke);
      return;
    }
    if (route.kind === 'agent') {
      if (!agentSession) {
        const session = route;
        agentSession = mountAgentSession(content, {
          goal: session.goal, view: session.view, adapter: agentAdapter, readChoices: readAgentChoices, makeId,
          back: () => { if (route === session) void openGoal(session.from.id, session.from.origin, 'open-agent'); },
          connections: () => { if (route === session) openSettings('connections'); },
          inbox: () => openAgentTool(session, { kind: 'browser-inbox' }),
          online: () => openAgentTool(session, { kind: 'online-discovery' }),
          panta: () => openAgentTool(session, { kind: 'panta' }),
          assess: vacancyId => openAgentTool(session, { kind: 'assessment', vacancyId }),
          packet: vacancyId => openAgentTool(session, { kind: 'packet', vacancyId }),
          campaignPacket: () => openAgentTool(session, { kind: 'campaign-packet' }),
          gmailApprovals: () => openAgentTool(session, { kind: 'gmail-approvals' }),
        });
      }
      return;
    }
    if (route.kind === 'agent-tool') {
      if (!agentTool) agentTool = mountAgentTool(route);
      return;
    }
    if (route.kind === 'portal-passwords') {
      if (!portalMounted) {
        content.replaceChildren();
        portalScreen.mount(content);
        portalMounted = true;
      }
      return;
    }
    if (route.kind === 'browser-companion') {
      if (!companionSettings) companionSettings = mountCompanionSetup(content, companionSetup, () => {
        if (route.kind !== 'browser-companion') return;
        route = { ...route, kind: 'settings' };
        render('open-browser-companion');
      }, announce);
      return;
    }
    if (route.kind === 'connections') {
      if (!connectionsMounted) {
        content.replaceChildren();
        connectionScreen.mount(content);
        connectionsMounted = true;
      }
      return;
    }
    if (route.kind === 'career-documents') {
      if (!careerDocumentsMounted) {
        careerDocumentsScreen.mount(content);
        careerDocumentsMounted = true;
      }
      return;
    }
    if (route.kind === 'directions') {
      if (!directionsMounted) { directionsMounted = true; directions.mount(content); }
      return;
    }
    if (route.kind === 'inbox') {
      if (!inbox) inbox = mountBrowserInbox(content, inboxApi, adapter, leaveListingRoute);
      return;
    }
    if (route.kind === 'listings') {
      if (!manualListings) manualListings = mountManualListings(content, manualApi, adapter, leaveListingRoute, route.from?.goal ?? null, makeId);
      return;
    }
    if (route.kind === 'applications') {
      if (!applications) applications = mountApplications(content, () => showToday('applications'));
      return;
    }
    if (route.kind === 'goal-draft') {
      if (!draftReview) {
        draftReview = mountGoalDraftReview(
          content, options.draftAdapter ?? createDraftAdapter(), () => goToday('goal-draft'),
          id => { void openGoal(id, 'confirmed'); }, draftRequest,
        );
      }
      return;
    }
    if (route.kind === 'profile') {
      if (!profileMounted) { content.replaceChildren(); profileMounted = true; profile.mount(content); }
      return;
    }
    if (route.kind === 'settings') {
      content.innerHTML = '<section class="detail"><h1 tabindex="-1" data-focus="settings-heading">Settings</h1><div class="actions form-actions">'
        + button('Connections', 'open-connections') + button('Portal passwords', 'open-portal-passwords')
        + button('Career documents', 'open-career-documents')
        + button('Kareero Companion', 'open-browser-companion')
        + button('Back', 'back-settings', { secondary: true }) + '</div></section>';
      restoreFocus(focus ?? 'settings-heading');
      return;
    }
    content.innerHTML = route.kind === 'today' ? todayMarkup() : route.kind === 'editor' ? editorMarkup() : detailMarkup(route);
    if (route.kind === 'editor' && draft) {
      const title = content.querySelector<HTMLInputElement>('#goal-title');
      const aim = content.querySelector<HTMLTextAreaElement>('#goal-aim');
      if (title) title.value = draft.title;
      if (aim) aim.value = draft.aim;
    }
    if (oldKey === 'open-confirmed' && confirmed && recent?.id === confirmed.id) oldKey = 'open-recent';
    if (searchGoal) {
      const host = content.querySelector<HTMLElement>('.goal-search-host')!;
      const shortlist = doc.createElement('div');
      host.before(shortlist);
      const origin = route;
      campaignShortlist = mountCampaignShortlist(shortlist, searchGoal.id, options.readCampaignShortlist,
        (panel, row, back) => {
          if (origin.kind !== 'detail') throw new Error('Goal detail unavailable');
          return mountSessionPacket(panel, { kind: 'agent', from: origin, goal: searchGoal, view: {} }, back, row);
        }, true);
      const listings = doc.createElement('div');
      host.before(listings);
      vacancies = mountVacancySearch(listings, searchGoal.id, options.vacancyAdapter);
      const received = doc.createElement('section');
      received.className = 'browser-shelf';
      host.before(received);
      goalListings = mountGoalBrowserListings(received, searchGoal.id, inboxApi, openInbox);
      const manual = doc.createElement('section');
      manual.className = 'browser-shelf';
      host.before(manual);
      goalManualListings = mountGoalManualListings(manual, searchGoal.id, manualApi, () => openListingRoute('listings'));
      const localSchedule = doc.createElement('section');
      localSchedule.className = 'browser-shelf local-search-schedule';
      host.before(localSchedule);
      schedule = mountLocalSearchSchedule(localSchedule, searchGoal);
      mountedSearchGoal = searchGoal.id;
      search.mount(host, searchGoal);
    }
    restoreFocus(focus ?? oldKey, focus ? undefined : selection);
  }

  async function loadEarlierGoals(afterGoalId?: string) {
    if (route.kind !== 'today' || earlier.state === 'loading') return;
    const sequence = ++earlierSequence;
    const owner = epoch;
    const before = afterGoalId ? earlier.goals : [];
    const key = (doc.activeElement as HTMLElement | null)?.dataset.focus;
    const initialFocus = focusVersion;
    earlier = { state: 'loading', goals: before, nextGoalId: afterGoalId ?? null };
    render();
    let result;
    try { result = await adapter.listSavedGoals(afterGoalId); }
    catch { result = { ok: false as const, code: 'store_unavailable' as const }; }
    if (disposed || owner !== epoch || sequence !== earlierSequence || route.kind !== 'today') return;

    const loadedIds = new Set(before.map(({ id }) => id));
    const page = result.ok && !result.value.goals.some(({ id }) => loadedIds.has(id)) ? result.value : null;
    const retainsFocus = (doc.activeElement as HTMLElement | null)?.dataset.focus === key && focusVersion === initialFocus;
    if (!page) {
      earlier.state = 'unavailable';
      render(retainsFocus && key === 'load-earlier-goals' ? 'retry-earlier-goals' : null);
      announce('Can’t check earlier goals right now.');
      return;
    }
    earlier = { state: 'ready', goals: [...before, ...page.goals], nextGoalId: page.nextGoalId };
    const added = page.goals.find(({ id }) => id !== recent?.id);
    const fromPageControl = key === 'load-earlier-goals' || key === 'retry-earlier-goals';
    render(retainsFocus && fromPageControl ? (added ? earlierGoalFocus(added.id) : 'toggle-earlier-goals') : null);
  }

  async function loadToday() {
    const seq = ++todaySequence;
    const owner = epoch;
    const focusedRetry = (doc.activeElement as HTMLElement | null)?.dataset.focus === 'retry-today';
    const retryFocusVersion = focusVersion;
    todayInFlightEpoch = owner;
    todayRead = 'loading';
    render();
    let result;
    try { result = await adapter.today(); } catch { result = { ok: false as const, code: 'store_unavailable' as const }; }
    if (disposed || seq !== todaySequence || owner !== epoch || route.kind !== 'today') return;
    todayInFlightEpoch = null;
    if (result.ok) { recent = result.value; todayRead = 'ready'; todayRetryVisible = false; }
    else { todayRead = 'unavailable'; todayRetryVisible = true; }
    const active = doc.activeElement as HTMLElement | null;
    const retryOwnedFocus = focusedRetry && active?.dataset.focus === 'retry-today' && focusVersion === retryFocusVersion;
    const nextFocus = result.ok && retryOwnedFocus ? (recent ? 'open-recent' : confirmed ? 'open-confirmed' : draft ? 'resume' : 'create') : null;
    render(nextFocus);
    if (!result.ok) announce('Can’t check saved goals right now.');
    if (refreshAfterToday) { refreshAfterToday = false; void loadToday(); }
  }

  function leaveCurrentGoal(enter: () => void) {
    if (leavingGoal) return;
    const previous = route;
    const decision = mountedSearchGoal ? search.beforeLeave() : true;
    if (decision === true) { enter(); return; }
    leavingGoal = true;
    void decision.then(canLeave => {
      leavingGoal = false;
      if (canLeave && !disposed && previous === route) enter();
    }, () => { leavingGoal = false; });
  }

  function openInbox() { openListingRoute('inbox'); }

  function openListingRoute(kind: ListingRoute['kind']) {
    const previous = route;
    if (previous.kind !== 'today' && previous.kind !== 'detail') return;
    leaveCurrentGoal(() => {
      epoch++;
      refreshAfterToday = false;
      route = { kind, from: previous.kind === 'detail' ? previous : null };
      render();
    });
  }

  function leaveListingRoute() {
    if (route.kind !== 'inbox' && route.kind !== 'listings') return;
    if (route.from) void openGoal(route.from.id, route.from.origin);
    else showToday(route.kind);
  }

  function openAgent() {
    const from = route;
    if (from.kind !== 'detail' || from.state !== 'ready' || !from.goal) return;
    const goal = from.goal;
    leaveCurrentGoal(() => {
      epoch++;
      route = { kind: 'agent', from, goal, view: {} };
      render();
    });
  }

  function openAgentTool(from: AgentRoute, tool: AgentTool) {
    if (route !== from) return;
    epoch++;
    route = { kind: 'agent-tool', from, tool };
    render();
  }

  function mountSessionPacket(host: HTMLElement, from: AgentRoute, onBack: () => void, target?: PacketEntryTarget) {
    const origin = route;
    function reviewCampaignEmail(receipt: PacketReceipt) {
      if (route !== origin || receipt.state !== 'saved' || receipt.binding.selection.goalId !== from.goal.id) return;
      const { campaignId, pantaContextId, assessmentId, source } = receipt.binding;
      if (target) {
        if (target.assessmentId !== assessmentId) return;
        if ('contextId' in target) {
          if (campaignId || pantaContextId !== target.contextId || !sameSelection(receipt.binding.selection, target.selection)
              || !samePublication(receipt.binding.eligibility.observationRevision, target.observation)) return;
        } else if (target.campaignId !== campaignId) return;
      }
      const handback = () => {
        if (!campaignId && !pantaContextId) return;
        from.view.campaignMail = { packet: campaignId ? { campaignId, assessmentId, operation: receipt.operation }
          : { contextId: pantaContextId!, assessmentId, operation: receipt.operation }, title: source.listingTitle };
        from.view.returnFocus = 'open-campaign-packet';
        epoch++;
        route = from;
        render();
        doc.getElementById('agent-applications')?.focus();
      };
      if (origin.kind === 'detail') leaveCurrentGoal(handback); else handback();
    }
    return mountCampaignPacketPicker(host, {
      goalId: from.goal.id, target, onBack, announce, call: options.careerDocumentsInvoke,
      onReviewEmail: reviewCampaignEmail,
      mountDelivery: (panel, receipt, backToPacket) => {
        let view: Mounted;
        const showDelivery = () => {
          view = mountApplicationDelivery(panel, {
            packet: receipt, deliver: applicationDelivery, onBack: backToPacket, announce, makeId,
            onReviewEmail: () => reviewCampaignEmail(receipt),
            onSetup: () => {
              view.dispose();
              view = mountCompanionSetup(panel, companionSetup, () => { view.dispose(); showDelivery(); }, announce);
            },
          });
        };
        showDelivery();
        return { dispose() { view.dispose(); } };
      },
    });
  }

  function mountAgentTool(page: AgentToolRoute): Mounted {
    const { from, tool } = page;
    function back(action?: AgentAction) {
      if (route !== page) return;
      if (action) from.view.handback = action;
      from.view.returnFocus = {
        panta: 'search-panta', 'browser-inbox': 'source-inbox', 'online-discovery': 'source-online',
        assessment: 'open-assessment', packet: 'open-packet', 'campaign-packet': 'open-campaign-packet',
        'gmail-approvals': 'open-gmail-approvals',
      }[tool.kind];
      epoch++;
      route = from;
      render();
    }
    if (tool.kind === 'online-discovery') return mountOnlineDiscovery(content, {
      goal: from.goal, service: onlineDiscovery, makeId, back,
      profile: options.profileAdapter, readShortlist: options.readCampaignShortlist,
      openPacket: (host, row, onBack) => mountSessionPacket(host, from, onBack, row),
      connections: () => { if (route === page) openSettings('connections'); },
    });
    if (tool.kind === 'gmail-approvals') return mountCampaignGmailMandate(content, {
      goal: from.goal, readChoices: readAgentChoices, makeId, back: () => back(), call: options.careerDocumentsInvoke,
    });
    if (tool.kind === 'campaign-packet') return mountSessionPacket(content, from, () => back());
    if (tool.kind === 'browser-inbox') return mountBrowserInbox(content, inboxApi, {
      listSavedGoals: async () => {
        const current = await adapter.get(from.goal.id);
        return current.ok ? { ok: true, value: { goals: [current.value], nextGoalId: null } } : current;
      },
    }, () => back());

    const panel = doc.createElement('section');
    panel.className = 'detail';
    panel.innerHTML = button('Back to agent session', 'back-agent-tool', { secondary: true });
    const child = doc.createElement('div');
    panel.append(child);
    content.replaceChildren(panel);
    const backControl = panel.querySelector<HTMLButtonElement>('[data-action="back-agent-tool"]')!;
    backControl.addEventListener('click', () => back());
    backControl.focus();
    if (tool.kind === 'panta') return mountVacancySearch(child, from.goal.id, options.vacancyAdapter, {
      initial: 'brief',
      onUseSaved: item => {
        if (item.goalId === from.goal.id) back({ kind: 'record_vacancy_search', vacancyId: item.vacancyId });
      },
    });
    const scope = { goalId: from.goal.id, vacancyId: tool.vacancyId };
    return tool.kind === 'assessment' ? mountVacancyAssessment(child, scope, () => back())
      : mountApplicationPacket(child, scope, () => back(), undefined, item => {
        if (item.operation.goalId === scope.goalId && item.operation.vacancyId === scope.vacancyId) {
          back({ kind: 'use_reviewed_packet', vacancyId: scope.vacancyId, packetOperationId: item.operation.operationId });
        }
      });
  }

  function openSettings(kind: SettingsRoute['kind'] = 'settings') {
    const from = route;
    if (isSettingsRoute(from)) return;
    const active = doc.activeElement;
    const focus = active instanceof HTMLElement ? active.dataset.focus ?? null : null;
    leaveCurrentGoal(() => {
      epoch++;
      refreshAfterToday = false;
      route = { kind, from, focus, direct: kind === 'connections' };
      render('settings-heading');
    });
  }

  function leaveSettings() {
    if (!isSettingsRoute(route)) return;
    const { from, focus } = route;
    epoch++;
    route = from;
    if (from.kind === 'agent') from.view.returnFocus = 'connections';
    if (from.kind === 'detail' && from.state === 'loading') {
      void openGoal(from.id, from.origin);
      return;
    }
    render(focus ?? 'nav-settings');
    if (from.kind === 'today') void loadToday();
  }

  function leaveConnections() {
    if (route.kind !== 'connections') return;
    if (route.direct) { leaveSettings(); return; }
    route = { ...route, kind: 'settings' };
    render('open-connections');
  }

  function goToday(origin: 'editor' | 'detail' | 'profile' | 'goal-draft' | 'nav') {
    leaveCurrentGoal(() => showToday(origin));
  }

  function showToday(origin: 'editor' | 'detail' | 'profile' | 'goal-draft' | 'nav' | 'directions' | 'inbox' | 'listings' | 'applications') {
    const previous = route;
    epoch++;
    refreshAfterToday = false;
    if (draft?.saved) draft = null;
    route = { kind: 'today' };
    if (mountedSearchGoal) announce('');
    let detailFocus = previous.kind === 'detail' && previous.origin !== 'recent' && confirmed && recent?.id !== confirmed.id
      ? 'open-confirmed' : 'open-recent';
    if (previous.kind === 'detail' && previous.origin === 'earlier') {
      detailFocus = earlier.goals.some(({ id }) => id === previous.id && id !== recent?.id)
        ? earlierGoalFocus(previous.id) : 'toggle-earlier-goals';
    }
    const focus = origin === 'detail' ? detailFocus : origin === 'directions' ? 'compare-directions' : origin === 'inbox' ? 'browser-inbox' : origin === 'listings' || origin === 'applications' ? origin : origin === 'goal-draft' ? 'open-goal-draft' : origin === 'profile' ? 'open-profile' : draft ? 'resume' : origin === 'editor' ? 'create' : null;
    render(focus);
    void loadToday();
  }

  function enterEditor(resume: boolean) {
    if (!resume) {
      if (draft) return;
      draft = { title: '', aim: '', id: null, attempt: null, uncertain: false, conflict: false, saving: false, saved: null, message: '', error: null, discardPrompt: false };
    }
    if (!draft) return;
    epoch++;
    refreshAfterToday = false;
    route = { kind: 'editor' };
    render(draft.conflict ? 'back-editor' : draft.uncertain ? 'save' : 'title');
  }

  async function openGoal(id: string, origin: DetailOrigin, returnFocus?: string) {
    epoch++;
    const owner = epoch;
    refreshAfterToday = false;
    route = { kind: 'detail', id, origin, state: 'loading' };
    render('detail-heading');
    let result;
    try { result = await adapter.get(id); } catch { result = { ok: false as const, code: 'store_unavailable' as const }; }
    if (disposed || epoch !== owner || route.kind !== 'detail' || route.id !== id) return;
    const opened = result.ok && result.value.id === id;
    if (result.ok && opened) route = { kind: 'detail', id, origin, state: 'ready', goal: result.value };
    else route = { kind: 'detail', id, origin, state: !result.ok && result.code === 'goal_not_found' ? 'missing' : 'unavailable' };
    const active = doc.activeElement as HTMLElement | null;
    const shouldFocusRetry = !opened && active?.dataset.focus === 'detail-heading';
    render(shouldFocusRetry ? 'retry-detail' : opened && active?.dataset.focus === 'detail-heading' ? returnFocus ?? null : null);
    if (!opened) announce(!result.ok && result.code === 'goal_not_found' ? 'This goal could not be found.' : 'Can’t open this goal right now.');
  }

  async function saveDraft() {
    const current = draft;
    if (!current || current.saving || current.saved || current.conflict) return;
    let input = current.attempt;
    if (!current.uncertain) {
      const checked = validateDraft(current.title, current.aim);
      if (!checked.ok) {
        current.error = { field: checked.field, message: checked.message };
        current.message = '';
        render(checked.field);
        announce(checked.message);
        return;
      }
      if (!current.id) {
        try { current.id = makeId(); }
        catch {
          current.message = 'Couldn’t prepare a goal safely. Your entries are still here.';
          render('save'); announce(current.message); return;
        }
      }
      input = { id: current.id, title: checked.title, aim: checked.aim };
      current.attempt = input;
    }
    if (!input) return;
    const initiatingKey = (doc.activeElement as HTMLElement | null)?.dataset.focus ?? null;
    const initiatingVersion = focusVersion;
    current.saving = true;
    current.error = null;
    current.message = 'Saving…';
    current.discardPrompt = false;
    render(); announce(current.message);
    let result;
    try { result = await adapter.create(input); } catch { result = { ok: false as const, code: 'save_outcome_unknown' as const }; }
    if (disposed || draft !== current) return;
    current.saving = false;
    const inEditor = route.kind === 'editor';
    const active = doc.activeElement as HTMLElement | null;
    const ownsFocus = inEditor && (initiatingKey === 'save' || initiatingKey === 'title' || initiatingKey === 'aim') && active?.dataset.focus === initiatingKey && focusVersion === initiatingVersion;
    if (result.ok) {
      const resumeOwnedFocus = route.kind === 'today' && active?.dataset.focus === 'resume';
      current.saved = result.value;
      current.uncertain = false;
      current.message = 'Goal saved on this device';
      confirmed = result.value;
      notice = current.message;
      if (!inEditor) draft = null;
      render(ownsFocus ? 'open-saved' : resumeOwnedFocus ? (recent?.id === confirmed.id ? 'open-recent' : 'open-confirmed') : null);
      announce(current.message);
      if (route.kind === 'today') {
        if (todayInFlightEpoch === epoch) refreshAfterToday = true;
        else void loadToday();
      }
      return;
    }
    if (result.code === 'request_conflict') {
      current.conflict = true;
      current.message = 'This goal conflicts with a saved record. Your entries are still here. Return or discard this draft before starting another.';
    } else if (current.uncertain || result.code === 'save_outcome_unknown') {
      current.uncertain = true;
      current.message = 'We can’t confirm whether this goal was saved. Your original request is kept here. Check and try again.';
    } else if (result.code === 'validation' && result.field !== 'id') {
      const messages: Record<Exclude<Field, 'id'>, string> = { title: 'Check the goal title and try again.', aim: 'Check the aim and try again.' };
      current.error = { field: result.field, message: messages[result.field] };
      current.message = '';
      render(ownsFocus ? result.field : null); announce(current.error.message); return;
    } else if (result.code === 'validation') {
      current.conflict = true;
      current.message = 'This goal could not be prepared. Your entries are still here. Return or discard this draft before starting another.';
    } else {
      current.message = 'Couldn’t save this goal. Your entries are still here.';
    }
    render(ownsFocus ? (current.conflict ? 'back-editor' : 'save') : null);
    announce(current.message);
  }

  function onInput(event: Event) {
    if (!draft || route.kind !== 'editor' || draft.saving || draft.uncertain || draft.saved || draft.conflict) return;
    const target = event.target;
    if (target instanceof HTMLInputElement && target.id === 'goal-title') draft.title = target.value;
    if (target instanceof HTMLTextAreaElement && target.id === 'goal-aim') draft.aim = target.value;
  }
  function onSubmit(event: Event) {
    if (event.target instanceof HTMLFormElement && event.target.id === 'goal-form') { event.preventDefault(); void saveDraft(); }
  }
  function onClick(event: Event) {
    const target = event.target instanceof Element ? event.target.closest<HTMLButtonElement>('button[data-action]') : null;
    if (!target || !root.contains(target)) return;
    switch (target.dataset.action) {
      case 'open-agent': openAgent(); break;
      case 'open-material-history':
        if (route.kind === 'detail' && route.state === 'ready') {
          route = { kind: 'goal-material-history', from: route };
          render();
        }
        break;
      case 'settings': openSettings(); break;
      case 'open-connections':
        if (route.kind === 'settings') { route = { ...route, kind: 'connections' }; render('settings-heading'); }
        break;
      case 'open-portal-passwords':
        if (route.kind === 'settings') { route = { ...route, kind: 'portal-passwords' }; render(); }
        break;
      case 'open-career-documents':
        if (route.kind === 'settings') { route = { ...route, kind: 'career-documents' }; render(); }
        break;
      case 'open-browser-companion':
        if (route.kind === 'settings') { route = { ...route, kind: 'browser-companion' }; render(); }
        break;
      case 'back-settings': leaveSettings(); break;
      case 'browser-inbox': openInbox(); break;
      case 'listings': openListingRoute('listings'); break;
      case 'applications':
        if (route.kind === 'today') { epoch++; refreshAfterToday = false; route = {kind: 'applications'}; render(); }
        break;
      case 'compare-directions': epoch++; refreshAfterToday = false; route = {kind: 'directions'}; render(); break;
      case 'today': if (route.kind !== 'today') goToday('nav'); break;
      case 'open-profile': epoch++; refreshAfterToday = false; route = { kind: 'profile' }; render(); break;
      case 'create': enterEditor(false); break;
      case 'resume': enterEditor(true); break;
      case 'back-editor': goToday('editor'); break;
      case 'back-detail': goToday('detail'); break;
      case 'retry-today': if (todayRead !== 'loading') void loadToday(); break;
      case 'open-goal-draft': epoch++; route = { kind: 'goal-draft' }; render(); break;
      case 'open-recent': if (recent) void openGoal(recent.id, 'recent'); break;
      case 'open-confirmed': if (confirmed) void openGoal(confirmed.id, 'confirmed'); break;
      case 'open-saved': if (draft?.saved) void openGoal(draft.saved.id, 'saved'); break;
      case 'toggle-earlier-goals':
        if (earlier.state === 'closed') void loadEarlierGoals();
        else { earlierSequence++; earlier = { state: 'closed', goals: [], nextGoalId: null }; render(); }
        break;
      case 'load-earlier-goals': if (earlier.nextGoalId) void loadEarlierGoals(earlier.nextGoalId); break;
      case 'retry-earlier-goals': if (earlier.state === 'unavailable') void loadEarlierGoals(earlier.nextGoalId ?? undefined); break;
      case 'open-earlier-goal': {
        const selected = earlier.goals.find(({ id }) => id === target.dataset.goalId && id !== recent?.id);
        if (route.kind === 'today' && selected) void openGoal(selected.id, 'earlier');
        break;
      }
      case 'retry-detail': if (route.kind === 'detail') void openGoal(route.id, route.origin); break;
      case 'ask-discard': if (draft && !draft.saving) { draft.discardPrompt = true; render('keep-draft'); } break;
      case 'keep-draft': if (draft) { draft.discardPrompt = false; render('ask-discard'); } break;
      case 'confirm-discard': if (draft && !draft.saving) { draft = null; notice = ''; goToday('editor'); } break;
    }
  }
  root.addEventListener('input', onInput);
  root.addEventListener('submit', onSubmit);
  root.addEventListener('click', onClick);
  function onFocusIn() { if (!restoringFocus) focusVersion++; }
  doc.addEventListener('focusin', onFocusIn, true);
  render();
  void loadToday();
  return { dispose() {
    schedule?.dispose();
    disposed = true;
    epoch++;
    todaySequence++;
    vacancies?.dispose();
    campaignShortlist?.dispose();
    goalListings?.dispose();
    goalManualListings?.dispose();
    inbox?.dispose();
    manualListings?.dispose();
    applications?.dispose();
    agentSession?.dispose();
    materialHistory?.dispose();
    agentTool?.dispose();
    companionSettings?.dispose();
    connectionScreen.dispose();
    portalScreen.dispose();
    careerDocumentsScreen.dispose();
    directions.unmount();
    search.dispose();
    profile.dispose();
    draftReview?.dispose();
    stopEntrance();
    doc.removeEventListener('focusin', onFocusIn, true);
    root.removeEventListener('input', onInput);
    root.removeEventListener('submit', onSubmit);
    root.removeEventListener('click', onClick);
    root.replaceChildren();
  } };
}

const root = document.querySelector<HTMLElement>('#app');
if (root) mountApp(root);
