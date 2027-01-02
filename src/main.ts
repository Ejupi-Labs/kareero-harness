import { invoke, isTauri } from '@tauri-apps/api/core';
import type { CvDraftWorkspace, CvWordingDeparture, CvWordingDepartureApproval, LocalOrderIntent } from './campaign-cv-draft';
import './styles.css';
import './saved-application-packets.css';
import './followed-companies.css';
import { button, createStatusPublisher, escapeHtml } from './workspace-controls';
import { watchPendingGoalFields } from './goal-field-position';
import { earlierGoalFocus, isEarlierGoal, renderGoalEditor, renderToday, updateGoalFieldError, watchSavedGoalPress, type Draft, type EarlierGoals, type TodayRead } from './goal-entry';
import { focusWithoutMovingReadingPosition, focusWorkspaceControl, restoringReadingPosition, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';
import { createLocalLetterModelTest } from './local-letter-model-test';
import { captureDocumentScroll } from './document-recovery-feedback';
import { createConnectionSettings, createNativeConnectionSettingsService } from './connection-settings';
import { createPortalCredentialSettings } from './portal-credentials';
import { mountVacancySourceTrial } from './vacancy-source-trial';
import { createNativeConnectionStatusReader } from './local-connection-status';
import { createNativeConnectionActions } from './native-connection-actions';
import { mountAgentSession, type AgentView } from './agent-session';
import { createAgentAdapter, createAgentChoices, type AgentAction, type AgentAdapter, type ReadAgentChoices } from './local-agent-session';
import { createOnlineDiscovery, type OnlineDiscovery } from './local-online-discovery';
import { mountOnlineDiscovery, type KeptSearch } from './online-discovery';
import { mountCampaignActivity } from './campaign-activity';
import { createLocalCampaignActivity } from './local-campaign-activity';
import { createCampaignRunSettings } from './local-campaign-run-settings';
import { mountApplicationPacket, type PacketDepartureApproval, type PacketDepartureRequest, type RegisterGoalPacket } from './application-packet';
import type { CapturedPacketEntry } from './captured-packet';
import type { CapturedAttachments } from './local-packets';
import { samePublication, sameSelection, type PacketEntryTarget } from './campaign-packet-row';
import { mountGoalMaterialHistory, type HistoryLetterEntry, type HistoryGraphicalEntry } from './goal-material-history';
import { mountCampaignPacketPicker } from './campaign-packet-picker';
import { mountCampaignGmailMandate } from './campaign-gmail-mandate';
import { createNeverApply } from './never-apply';
import type { PacketOperation, PacketReceipt } from './campaign-document-packet';
import { mountApplicationDelivery, type ApplicationDelivery } from './application-delivery';
import { mountCompanionSetup, type CompanionSetup } from './companion-setup';
import { createNativeCompanionSetup } from './native-companion-setup';
import { createVacancyCheckAdapter, type VacancyCheckAdapter } from './vacancy-check';
import { createWaysAdapter, providePacketPageLinks, type Listed } from './application-ways';
import { createNativeApplicationDelivery, createNativeApplicationReadiness } from './native-application-delivery';
import { mountVacancyAssessment } from './vacancy-assessment';
import type { PreviousReportSaves } from './previous-report-saves';
import { mountPriorApplicationHistory, type PriorApplicationReports, type SelectedHistoryPosting } from './prior-application-history';
import { matchPersonalHistoryReply, mountPersonalHistoryReply } from './personal-history-reply';
import type { HistoryReplyHandoff } from './campaign-history-replies';
import { mountVerifiedOpeningHistory, type OriginalAssessment } from './verified-opening-assessment';
import { mountVerifiedOpenings, verifiedOpeningActivationKey, type VerifiedOpeningReader } from './verified-openings';
import { companyEntryUnavailable, companyOpeningStatus, companyRecordsUnavailable, mountFollowedCompaniesArrival, retainFollowedCompaniesOpener, type FollowedCompaniesOpener } from './followed-companies-arrival';
import { createFollowedCompaniesNative, type CompanyShelf } from './native-followed-companies';
import { isStoppedShelf, stoppedFollowedCompanies } from './followed-companies-stopped';
import { mountFollowedCompanies } from './followed-companies';
import { createOpenApplicationNative } from './open-application-native';
import { createCompanyPrioritiesNative } from './company-priorities-native';
import { createCompanyNotePort } from './private-experience-native';
import { mountExcludedEmployers, type ExcludedEmployersPort, type SavedEmployerExclusionPort } from './excluded-employers';
import { mountCampaignShortlist, type ReadCampaignShortlist } from './campaign-shortlist';
import { createApplicationFollowup, type SentApplicationRecords } from './application-followup';
import { createApplicationFollowupAdapter, type ApplicationFollowupAdapter } from './local-application-followup';
import markUrl from './assets/kareero-mark.png';
import artworkNotice from './assets/NOTICE.md?raw';
import { mountEntrance } from './entrance';
import { mountGoalDraftReview } from './goal-draft-review';
import { createDraftAdapter, type DraftAdapter } from './local-goal-drafts';
import { createCareerProfile } from './career-profile';
import { createContactDetailsAdapter, type ContactDetailsAdapter } from './contact-details';
import { applicantProfileNotice, applicantProfileProblem, applicantSetupAction } from './applicant-profile-notice';
import { createApplicantEnrollment, createApplicantReturn, createApplicantReview } from './native-applicant-review';
import { mountWritingPreferences } from './writing-preferences';
import { createWritingPreferenceAdapter } from './native-writing-preference-command';
import type { WritingPreferenceAdapter } from './writing-preference-view-contract';
import { createDirectionComparison } from './compare-directions';
import type { DirectionAdapter } from './local-directions';
import { savedTime } from './saved-opportunities';
import { createBrowserInbox, type BrowserInbox, type BrowserListing } from './browser-listings';
import { followLinkedPreparation, mountBrowserInbox, mountGoalBrowserListings, type BrowserAssignment } from './browser-inbox';
import { isListingEnterModifier, listingEnterKey, type ListingEnterPress } from './listing-decision';
import { createManualListings, type ManualListings } from './local-manual-listings';
import { mountGoalManualListings, mountManualListings } from './manual-listings';
import { createGoalSearch } from './goal-search';
import type { SearchAdapter } from './local-search';
import { nativeVerifiedOpenings } from './native-verified-openings';
import { bindInspectionNavigation } from './saved-cv-receipt';
import { openPersonGoal, materialsNavigationEnabled, type RetainedSearchEntry, type SavedGoalFeatureEntry } from './retained-search-entry';
import { mountVacancySearch } from './vacancy-search';
import { createCurrentPantaForms } from './current-panta-form';
import { mountLocalSearchSchedule } from './local-search-schedule';
import type { VacancyAdapter } from './vacancy-reads';
import type { ProfileAdapter } from './local-profile-facts';
import { createNativeCareerDocuments } from './native-career-documents';
import { createGoalAdapter, isGoalId, newGoalId, validateDraft, validateGoalField, type Field, type Goal, type GoalAdapter, type GoalSummary, type Invoke } from './local-goals';

type DetailOrigin = 'recent' | 'confirmed' | 'saved' | 'earlier';
type Detail = { entry?: RetainedSearchEntry; kind: 'detail'; expandedSources?: string[]; returnFocus?: string; id: string; origin: DetailOrigin;
  state: 'loading' | 'ready' | 'unavailable' | 'missing'; goal?: Goal; restoreHistoryAccess?: boolean };
type ListingRoute = { kind: 'inbox'; from: Detail | null } | { kind: 'listings'; from: Detail | null };
type AgentRoute = { entry?: RetainedSearchEntry; kind: 'agent'; from: Detail; goal: Goal; view: AgentView;
  returnAction?: 'open-saved-search'; historyReturnPress?: ListingEnterPress };
type AgentTool = { kind: 'verified-openings' } | { kind: 'verified-opening-history' } | { kind: 'panta' } | { kind: 'browser-inbox' } | { kind: 'online-discovery' }
  | { kind: 'campaign-packet' } | { kind: 'gmail-approvals' } | { kind: 'assessment'; vacancyId: string }
  | { kind: 'packet'; vacancyId: string; captured?: Extract<CapturedPacketEntry, { origin: 'agent' }>; resume?: CapturedAttachments };
type PriorHistoryChild = SavedGoalFeatureEntry<'prior_application_history'>;
type PriorHistoryRoute = { kind: 'prior-application-history'; from: Detail; posting: SelectedHistoryPosting;
  child?: PriorHistoryChild; originalAcceptance?: string; restoreChild(child: PriorHistoryChild | undefined): void };
type HistoryReplyRoute = Omit<Parameters<typeof mountPersonalHistoryReply>[1], 'back' | 'adapter' | 'makeId'> & {
  kind: 'personal-history-reply'; from: Detail; entry: RetainedSearchEntry;
};
type VerifiedChild = SavedGoalFeatureEntry<'verified_openings'>;
type AgentToolRoute = { child?: VerifiedChild; documentPacket?: boolean; entry?: RetainedSearchEntry; kind: 'agent-tool'; from: AgentRoute; tool: AgentTool;
  historyBack?: HTMLButtonElement; historyBackPress?: ListingEnterPress };
type VerifiedOpeningsRoute = { child?: VerifiedChild; kind: 'verified-openings'; from: Detail; goal: Goal; history: boolean; searchTerms?: string };
type FollowedCompaniesRoute = {
  kind: 'followed-companies';
  from: Detail;
  goal: Goal;
  child?: SavedGoalFeatureEntry<'followed_companies'>;
  status: string;
  searchTerms?: string;
};
type WorkRoute = PriorHistoryRoute | HistoryReplyRoute | FollowedCompaniesRoute | VerifiedOpeningsRoute | { kind: 'goal-material-history'; from: Detail; entry?: RetainedSearchEntry; letter?: HistoryLetterEntry; graphical?: HistoryGraphicalEntry } | { kind: 'today' } | { kind: 'editor' } | { kind: 'profile' } | { kind: 'directions' } | { kind: 'goal-draft' } | ListingRoute | { kind: 'applications' } | { kind: 'campaign-activity'; todayTop: number } | Detail | AgentRoute | AgentToolRoute;
type SettingsRoute = ({ kind: 'settings' } | { kind: 'connections' } | { kind: 'portal-passwords' } | { kind: 'career-documents' } | { kind: 'browser-companion' } | { kind: 'vacancy-sources' } | { kind: 'writing-preferences' })
  & { from: WorkRoute; entry?: RetainedSearchEntry; focus: string | null; direct: boolean };
type Route = WorkRoute | SettingsRoute;
const isSettingsRoute = (route: Route): route is SettingsRoute =>
  route.kind === 'settings' || route.kind === 'connections' || route.kind === 'portal-passwords' || route.kind === 'career-documents' || route.kind === 'browser-companion' || route.kind === 'vacancy-sources' || route.kind === 'writing-preferences';
type Mounted = { dispose(): void; listRetainedCollections?: () => ReturnType<RetainedSearchEntry['list']> };
type Options = {
  adapter?: GoalAdapter;
  retainedInvoke?: Invoke;
  officialCompanyChecks?: boolean;
  officialCompanyWebsites?: boolean;
  openApplicationInvoke?: Invoke;
  companyPrioritiesInvoke?: Invoke;
  employerExclusion?: {
    forGoal(entry: RetainedSearchEntry): ExcludedEmployersPort | undefined;
    forSavedCompany(entry: SavedGoalFeatureEntry<'followed_companies'>): SavedEmployerExclusionPort | undefined;
  };
  profileAdapter?: ProfileAdapter;
  contactDetailsAdapter?: ContactDetailsAdapter;
  writingPreferences?: WritingPreferenceAdapter;
  writingPreferenceInvoke?: Invoke;
  directionAdapter?: DirectionAdapter;
  draftAdapter?: DraftAdapter;
  searchAdapter?: SearchAdapter;
  vacancyAdapter?: VacancyAdapter;
  readCampaignShortlist?: ReadCampaignShortlist;
  priorApplicationReports?: PriorApplicationReports;
  campaignEmailHistory?: boolean;
  /** Whether this host can ever read applicant records. */
  applicantRecords?: boolean;
  applicantProfile?: () => Promise<unknown>;
  previousReportSaves?: PreviousReportSaves;
  verifiedOpenings?: (goal: Goal, surface: 'direct' | 'agent') => VerifiedOpeningReader | undefined;
  inboxAdapter?: BrowserInbox;
  manualListingsAdapter?: ManualListings;
  applicationFollowupAdapter?: ApplicationFollowupAdapter;
  agentAdapter?: AgentAdapter;
  onlineDiscovery?: OnlineDiscovery;
  campaignActivityInvoke?: Invoke;
  readAgentChoices?: ReadAgentChoices;
  connectionInvoke?: Invoke;
  careerDocumentsInvoke?: Invoke;
  vacancySourceInvoke?: Invoke;
  applicationDelivery?: ApplicationDelivery;
  companionInvoke?: Invoke;
  vacancyCheck?: VacancyCheckAdapter;
  companionSetup?: CompanionSetup;
  makeId?: () => string;
  entrance?: boolean;
};
export function mountApp(root: HTMLElement, options: Options = {}): { dispose(): void; listRetainedCollections(): ReturnType<RetainedSearchEntry['list']> } {
  const adapter = options.adapter ?? createGoalAdapter();
  const currentPantaForms = createCurrentPantaForms();
  const makeId = options.makeId ?? newGoalId;
  const doc = root.ownerDocument;
  const hostWindow = doc.defaultView as (Window & {
    __KAREERO_APPLICANT_RECORDS__?: unknown;
    __KAREERO_WRITING_PREFERENCES__?: unknown;
    __KAREERO_CAMPAIGN_EMAIL_HISTORY__?: unknown;
    __KAREERO_COMPANY_SOURCE_CHECK__?: unknown;
    __KAREERO_COMPANY_WEBSITE__?: unknown;
    __KAREERO_OPEN_APPLICATION__?: unknown;
    __KAREERO_COMPANY_PRIORITIES__?: unknown;
    __KAREERO_PRIVATE_COMPANY_NOTE__?: unknown;
  }) | null;
  // Only the native host states whether applicant records can ever be read here.
  const applicantHost = hostWindow?.__KAREERO_APPLICANT_RECORDS__ === 1 && isTauri();
  // Outside the desktop, in a browser preview or a component test, no native side speaks.
  const desktop = !!(globalThis as { isTauri?: unknown }).isTauri;
  const applicantRecords = options.applicantRecords ?? (!desktop || applicantHost);
  const readApplicantProfile = options.applicantProfile ??
    (applicantHost ? () => invoke('read_applicant_profile_state') : undefined);
  let profileNotice: { route: Route; node: HTMLElement } | undefined;
  let profileGoalReturn: { from: Detail; focus: string; page: string; posting?: SelectedHistoryPosting } | undefined;
  const officialCompanyChecks = options.officialCompanyChecks ??
    (hostWindow?.__KAREERO_COMPANY_SOURCE_CHECK__ === 1 && isTauri());
  const officialCompanyWebsites = options.officialCompanyWebsites ??
    (hostWindow?.__KAREERO_COMPANY_WEBSITE__ === 1 && isTauri());
  const openApplicationInvoke = options.openApplicationInvoke ??
    (hostWindow?.__KAREERO_OPEN_APPLICATION__ === 1 && isTauri() ? invoke : undefined);
  const companyPrioritiesInvoke = options.companyPrioritiesInvoke ??
    (hostWindow?.__KAREERO_COMPANY_PRIORITIES__ === 1 && isTauri() ? invoke : undefined);
  const privateCompanyNotes = hostWindow?.__KAREERO_PRIVATE_COMPANY_NOTE__ === 1 && isTauri();
  const campaignEmailHistory = options.campaignEmailHistory ??
    (hostWindow?.__KAREERO_CAMPAIGN_EMAIL_HISTORY__ === 1 && isTauri());
  // The host marker advertises the command. Applicant authority is verified by native reads.
  const writingInvoke = options.writingPreferenceInvoke ?? (!options.writingPreferences &&
    hostWindow?.__KAREERO_WRITING_PREFERENCES__ === 1 && isTauri() ? invoke : undefined);
  const writingPreferences = options.writingPreferences ?? (writingInvoke
    ? createWritingPreferenceAdapter(writingInvoke, makeId) : undefined);
  const agentAdapter = options.agentAdapter ?? createAgentAdapter();
  const onlineDiscovery = options.onlineDiscovery ?? createOnlineDiscovery();
  const activity = createLocalCampaignActivity(options.campaignActivityInvoke);
  const activitySettings = createCampaignRunSettings(options.campaignActivityInvoke);
  let campaignActivity: Mounted | null = null;
  const readAgentChoices = options.readAgentChoices ?? createAgentChoices();
  let materialHistory: Mounted | null = null;
  let writingPreferencesView: Mounted | null = null;
  let verifiedOpenings: Mounted | null = null;
  // A local request identifies what to Check. Each returning shelf must read the same native reference again.
  const unconfirmedAssessments = new Map<string, Map<string, OriginalAssessment>>();
  function pendingAssessments(goal: Goal) {
    let requests = unconfirmedAssessments.get(goal.id);
    if (!requests) {
      requests = new Map();
      unconfirmedAssessments.set(goal.id, requests);
    }
    return requests;
  }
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
  let openingKey: string | null = null;
  let verifiedEntryKey: string | undefined;
  let pendingOpeningPress: ListingEnterPress | undefined;
  let inboxExitPress: ListingEnterPress | undefined;
  let returnedInboxPress: { key: string; modifierChanged: boolean; control: HTMLButtonElement } | undefined;
  const goalDepartureKeys = new Map<string, { start: KeyboardEvent; departure: boolean }>();
  let companyEntryKey: string | undefined;
  let companyArrival: ReturnType<typeof mountFollowedCompaniesArrival> | undefined;
  let companyArrivalPage: FollowedCompaniesRoute | undefined;
  let companyWorkspace: ReturnType<typeof mountFollowedCompanies> | undefined;
  let exclusionsWorkspace: ReturnType<typeof mountExcludedEmployers> | undefined;
  let exclusionsGoal: Detail | undefined;
  let stopCaretCorrection: (() => void) | undefined;
  let todayPosition = 0;
  const reading = watchReadingPosition(doc);
  const goalPress = watchSavedGoalPress(root, () => {
    // Cancel a queued reveal and its resize follow-up on an already focused opener.
    focusVersion++;
    reading.trackFocus(null);
  });

  root.innerHTML = `<div class="app-shell"><header class="app-header"><div class="brand"><img src="${markUrl}" alt="" width="32" height="32"><p>Kareero</p></div><nav class="workspace-nav" aria-label="Workspace"><button type="button" class="nav-current" data-action="today" data-focus="nav-today" aria-current="page">Today</button><button type="button" class="nav-link" data-action="settings" data-focus="nav-settings">Settings</button></nav></header><div class="workspace"><main id="main-content" class="content"></main><div class="entrance" aria-hidden="true"></div></div><footer class="app-footer"><details><summary>Artwork notice</summary><p>${escapeHtml(artworkNotice.replace(/^# Kareero artwork\s*/, ''))}</p></details></footer></div>`;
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
  type WritingProfileDestination = 'writing-settings' | 'writing-letter';
  let writingProfileReturn: { from: Route; destination: WritingProfileDestination; panel: HTMLElement;
    position: ReturnType<typeof captureDocumentScroll>; opener: HTMLElement | null; returnPreparation?: (restoreFocus: boolean) => void } | undefined;
  const contactDetailsAdapter = options.contactDetailsAdapter ?? createContactDetailsAdapter();
  // What pages of documents need to say what a document lacks and to fill it in.
  const detailsSaved = new Set<() => void>();
  const savingContactDetails: ContactDetailsAdapter = { read: () => contactDetailsAdapter.read(),
    save: input => contactDetailsAdapter.save(input).finally(() => detailsSaved.forEach(saved => saved())) };
  const documentContact = { read: () => contactDetailsAdapter.read(), open: openContactDetails,
    watch(saved: () => void) { detailsSaved.add(saved); return () => { detailsSaved.delete(saved); }; } };
  const profile = createCareerProfile({ adapter: options.profileAdapter, makeId, onBack: returnFromCareerProfile,
    returnTo: () => writingProfileReturn?.destination ?? (profileGoalReturn ? 'goal' : undefined),
    applicantSetup: applicantRecords || !!writingInvoke,
    chosenPage: () => profileGoalReturn?.page,
    onChosenPage: () => { void reopenChosenPage(); },
    onImportCv: openCvImport,
    writingPreferences: writingPreferencesFromProfile,
    contactDetails: savingContactDetails,
    ...(writingInvoke ? {
      reviewApplicant: createApplicantReview(writingInvoke, undefined, 'profile_and_writing'),
      applicantEnrollment: createApplicantEnrollment(writingInvoke, 'profile_and_writing'),
      applicantReturn: createApplicantReturn(writingInvoke),
    } : {}),
    announce: message => { if (writingProfileReturn) publishStatus(message); else announce(message); },
  });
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
  let mountedEntry: RetainedSearchEntry | undefined;
  const releaseInspectionNavigation = doc.defaultView && bindInspectionNavigation(doc.defaultView, async () => {
    const page = route;
    if (page.kind !== 'detail' && page.kind !== 'goal-material-history' &&
      !(page.kind === 'agent-tool' && (page.tool.kind === 'campaign-packet' || page.documentPacket))) return false;
    const entry = page.entry;
    return !!entry && await entry.ready() && route === page && page.entry === entry;
  });
  let mountedVerifiedChild: VerifiedChild | undefined;
  let mountedFollowedCompanies: SavedGoalFeatureEntry<'followed_companies'> | undefined;
  let mountedSearchGoal: GoalSummary | null = null;
  let goalDeparture: { route: Route; opener: HTMLElement | null; lifetime: AbortController } | undefined;
  const goalPackets = new Map<PacketDepartureRequest, string>();
  // Every screen holding typed wording. An exit asks each of them.
  const wordingDepartures = new Set<CvWordingDeparture>();
  const localCvOrder = new Map<string, LocalOrderIntent>();
  // Each goal's unfinished online search, for this run of the app.
  const keptSearches = new Map<string, KeptSearch>();
  function keptSearch(goalId: string) {
    const kept = keptSearches.get(goalId) ?? {};
    keptSearches.set(goalId, kept);
    return kept;
  }
  const cvDraftWorkspace: CvDraftWorkspace = {
    holdLeave(owner) {
      cancelGoalDeparture();
      wordingDepartures.add(owner);
      return () => { if (wordingDepartures.delete(owner)) cancelGoalDeparture(); };
    },
    orderIntent(binding) { return localCvOrder.get(binding.draftId); },
    rememberOrder(binding, intent) {
      if (intent) localCvOrder.set(binding.draftId, intent);
      else localCvOrder.delete(binding.draftId);
    },
  };
  let vacancies: ReturnType<typeof mountVacancySearch> | null = null;
  let campaignShortlist: Mounted | null = null;
  let priorHistory: ReturnType<typeof mountPriorApplicationHistory> | null = null;
  let historyReply: ReturnType<typeof mountPersonalHistoryReply> | null = null;
  let schedule: ReturnType<typeof mountLocalSearchSchedule> | null = null;
  const inboxApi = options.inboxAdapter ?? createBrowserInbox();
  const browserAssignments: BrowserAssignment[] = [];
  const manualApi = options.manualListingsAdapter ?? createManualListings();
  let inbox: ReturnType<typeof mountBrowserInbox> | null = null;
  let manualListings: ReturnType<typeof mountManualListings> | null = null;
  let goalManualListings: ReturnType<typeof mountGoalManualListings> | null = null;
  const mountApplications = createApplicationFollowup(options.applicationFollowupAdapter ?? createApplicationFollowupAdapter(), makeId);
  let applications: Mounted | null = null;
  let agentSession: ReturnType<typeof mountAgentSession> | null = null;
  let agentTool: Mounted | null = null;
  const settingsWindow = doc.defaultView as (Window & { __KAREERO_SAVED_MODEL_CHECK__?: unknown; __KAREERO_LETTER_MODEL_TEST__?: unknown }) | null;
  const connectionScreen = createConnectionSettings({
    letterModelTest: settingsWindow?.__KAREERO_LETTER_MODEL_TEST__ === 1 && isTauri()
      ? createLocalLetterModelTest(options.connectionInvoke, makeId) : undefined,
    savedModelChecks: settingsWindow?.__KAREERO_SAVED_MODEL_CHECK__ === 1 && isTauri(),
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
  let vacancySourceTrial: Mounted | null = null;
  const companionSetup = options.companionSetup ?? createNativeCompanionSetup(options.companionInvoke);
  const vacancyCheck = options.vacancyCheck ?? createVacancyCheckAdapter();
  const applicationWays = createWaysAdapter(options.careerDocumentsInvoke);
  providePacketPageLinks(content, {
    reviewWithGmail(version, opener) {
      // Documents chosen for mail before would stand in place of this version.
      openGoalAgent(version.goalId, { campaignMail: undefined, handback: {
        kind: 'use_reviewed_packet', vacancyId: version.vacancyId, packetOperationId: version.operationId,
      } }, opener);
    },
    canOpen: listed => listed.listed !== 'form_page' && listed.listed !== 'unlisted' && listed.listed !== 'imported_history',
    open: openEarlierApplication,
  });

  function openEarlierApplication(listed: Listed, opener: HTMLButtonElement) {
    if (listed.listed === 'test_portal_applications') {
      leaveCurrentGoal(() => {
        epoch++;
        refreshAfterToday = false;
        // A browser form page opened from the list closes, so that the list is shown.
        applications?.dispose();
        applications = null;
        route = { kind: 'applications' };
        render();
      }, opener);
    } else if (listed.listed === 'goal_applications') {
      openGoalAgent(listed.goalId, { returnFocus: 'applications-heading' }, opener);
    } else if (listed.listed === 'gmail_approvals') {
      openGoalAgent(listed.goalId, {}, opener, session => openAgentTool(session, { kind: 'gmail-approvals' }));
    }
  }

  /** Enter the Agent session of a goal from a packet page, asking like every other way out. */
  function openGoalAgent(goalId: string, view: AgentView, opener: HTMLButtonElement | undefined, then?: (session: AgentRoute) => void) {
    if (route.kind === 'agent-tool' && route.from.goal.id === goalId) {
      const page = route;
      leaveCurrentGoal(() => {
        if (route !== page) return;
        const session = page.from;
        Object.assign(session.view, view);
        session.entry = page.entry?.move('enter_person_agent');
        epoch++;
        route = session;
        render();
        then?.(session);
      }, opener);
      return;
    }
    if (route.kind === 'agent' && route.goal.id === goalId) {
      const session = route;
      // The applications of this goal are on this screen, so nothing is left.
      if (then) leaveCurrentGoal(() => then(session), opener);
      else content.querySelector<HTMLElement>('[data-agent-focus="applications-heading"]')?.focus();
      return;
    }
    const enter = () => {
      const from = route;
      if (from.kind !== 'detail' || from.state !== 'ready' || !from.goal || from.id !== goalId) return;
      epoch++;
      const session: AgentRoute = {
        kind: 'agent', from: rememberOpenSources(from), goal: from.goal, view, entry: from.entry?.move('enter_person_agent'),
      };
      route = session;
      render();
      then?.(session);
    };
    if (route.kind === 'detail' && route.state === 'ready' && route.id === goalId) leaveCurrentGoal(enter, opener);
    // An earlier application of another goal: that goal is opened first.
    else leaveCurrentGoal(() => { void openGoal(goalId, 'earlier').then(enter); }, opener);
  }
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
    announce: message => { if (writingProfileReturn) publishStatus(message); else announce(message); },
    onBack: () => {
      if (cvImport) { returnFromCvImport(); return; }
      if (route.kind !== 'career-documents') return;
      // Opened from another page, which Back returns to.
      if (route.direct) { leaveSettings(); return; }
      route = { ...route, kind: 'settings' };
      render('open-career-documents');
    },
  });
  let careerDocumentsMounted = false;
  // The import opens over the page which asked for it, so that page keeps what was typed or chosen there.
  // The page of contact details opens over a page in the same way.
  let cvImport: { route: Route; page: HTMLElement; panel: HTMLElement; returned: () => void; leave: () => void;
    position: ReturnType<typeof captureDocumentScroll> } | undefined;
  let goalListings: ReturnType<typeof mountGoalBrowserListings> | null = null;

  const publishStatus = createStatusPublisher(live);
  let lastAppStatusPublication: Readonly<{ current(): boolean }> | undefined;
  let announcedProblem: Draft['error'] = null;
  function announce(message: string, problem: Draft['error'] = null) {
    if (writingProfileReturn) return;
    announcedProblem = problem;
    const publication = publishStatus(message);
    lastAppStatusPublication = Object.freeze({ current: publication.current });
    return publication;
  }

  function restoreFocus(key: string | null, selection?: [number | null, number | null, 'backward' | 'forward' | 'none' | null],
    preserveScroll = false, revealCurrentProblem = false, fallback?: string) {
    if (!key) return;
    const target = root.querySelector<HTMLElement>(`[data-focus="${key}"]`);
    if (!target) {
      if (fallback) restoreFocus(fallback, undefined, preserveScroll);
      return;
    }
    if (target === doc.activeElement) {
      // An implicit submit can add a reason below the field without changing focus.
      if (revealCurrentProblem && !preserveScroll) {
        revealWorkspaceControl(target, target.closest<HTMLElement>('[data-focus-context]'));
        reading.revealed();
      }
      return;
    }
    restoringFocus = true;
    try {
      if (preserveScroll) {
        focusWithoutMovingReadingPosition(target);
        reading.trackFocus(null);
      }
      else if (route.kind === 'today' || route.kind === 'editor' || route.kind === 'detail' || route.kind === 'followed-companies') {
        focusWorkspaceControl(target, target.closest<HTMLElement>('[data-focus-context]'));
        reading.revealed();
      } else {
        target.focus();
      }
    } finally { restoringFocus = false; }
    if (selection && (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)) {
      if (selection[0] !== null && selection[1] !== null) target.setSelectionRange(selection[0], selection[1], selection[2] ?? 'none');
    }
  }

  function detailMarkup(view: Detail): string {
    const back = button('Back to Today', 'back-detail', { secondary: true, focus: 'back-detail' });
    if (view.state === 'loading') return `<section class="detail" aria-labelledby="saved-goal-heading" aria-busy="true"><h1 id="saved-goal-heading" tabindex="-1" data-focus="detail-heading">Opening goal</h1><p class="supporting">Loading saved goal…</p>${back}</section>`;
    if (view.state !== 'ready' || !view.goal) {
      const historyUnavailable = view.restoreHistoryAccess && view.state !== 'missing';
      const heading = historyUnavailable ? 'Application history unavailable' : 'Goal unavailable';
      const reason = view.state === 'missing' ? 'This goal could not be found.'
        : historyUnavailable ? 'Can’t restore application history for this goal right now.' : 'Can’t open this goal right now.';
      return `<section class="detail"><h1 tabindex="-1" data-focus="detail-heading">${heading}</h1><div class="feedback"><p>${reason} Your saved work has not been changed.</p>${button('Try opening again', 'retry-detail', { focus: 'retry-detail' })}</div>${back}</section>`;
    }
    const { title, aim, createdAt } = view.goal;
    return `<section class="goal-workspace" aria-labelledby="saved-goal-heading">
      <header class="goal-heading" data-focus-context>
        <div>
          <h1 id="saved-goal-heading" tabindex="-1" data-focus="detail-heading">${escapeHtml(title)}</h1>
          <p class="goal-date">Saved on this device · <time datetime="${escapeHtml(createdAt)}">${escapeHtml(savedTime(createdAt))}</time></p>
        </div>
        ${back}
      </header>
      <div class="goal-actions" role="group" aria-label="Continue this goal" data-focus-context>
        <h2>Work on this goal</h2>
        <div class="actions">
          ${button('Open agent session', 'open-agent')}
          ${button('Search saved vacancies', 'open-saved-search', { secondary: true })}
          ${button('Document review history', 'open-material-history', { secondary: true })}
        </div>
        <p>Find documents and saved application packets in review history.</p>
      </div>
      ${aim ? `<p class="goal-aim">${escapeHtml(aim)}</p>` : ''}
      <section class="saved-opportunities" aria-labelledby="saved-opportunities-heading">
        <h2 id="saved-opportunities-heading">Saved opportunities</h2>
        <div class="saved-sources">
          <div class="browser-shelf"></div>
          <div class="manual-shelf"></div>
          <div class="panta-shelf"></div>
        </div>
        ${options.employerExclusion ? '<div data-excluded-employers></div>' : ''}
        <div data-never-apply></div>
      </section>
      <div class="goal-task" data-focus-context>
        <div><h2>Add a listing</h2><p>Review a waiting browser listing or enter a posting yourself.</p></div>
        <div class="actions listing-entry"></div>
      </div>
      <div class="goal-shortlist"></div>
      ${applicantRecords && (options.verifiedOpenings || view.entry) ? `<div class="actions">${button('Requirements and evidence for previously verified openings', 'verified-opening-history', { secondary: true })}</div>` : ''}
      <div class="goal-panta"></div>
      ${applicantRecords ? `<div class="actions form-actions">
        ${button('Previously verified openings', 'verified-openings', { secondary: true })}
        ${button('Followed companies', 'open-followed-companies', { secondary: true })}
      </div>` : ''}
      <section class="local-search-schedule"></section>
      <div class="goal-search-host"></div>
    </section>`;
  }

  function mountGoalExclusions(view: Detail) {
    const neverApply = view.goal && content.querySelector<HTMLElement>('[data-never-apply]');
    if (neverApply && !neverApply.childElementCount) {
      neverApply.append(createNeverApply(doc, { goalId: view.goal!.id }));
    }
    if (!options.employerExclusion || !view.entry || exclusionsGoal === view) return;
    const host = content.querySelector<HTMLElement>('[data-excluded-employers]');
    const port = host && options.employerExclusion.forGoal(view.entry);
    if (!host || !port) return;
    exclusionsGoal = view;
    exclusionsWorkspace = mountExcludedEmployers(host, port, () => !disposed && route === view);
  }

  function updateNavigation() {
    shell.dataset.route = route.kind;
    for (const [control, activePage] of [[todayNav, route.kind === 'today'], [settingsNav, isSettingsRoute(route)]] as const) {
      control.className = activePage ? 'nav-current' : 'nav-link';
      if (activePage) control.setAttribute('aria-current', 'page');
      else control.removeAttribute('aria-current');
    }
  }

  function render(focus: string | null = null, position: {
    top?: number; preserve?: boolean; fallback?: string; preserveFocus?: boolean;
    historyReturn?: SelectedHistoryPosting;
  } = {}, companyOpener?: FollowedCompaniesOpener) {
    if (route.kind !== 'inbox' || route.from) inboxExitPress = undefined;
    if (route.kind !== 'today') returnedInboxPress = undefined;
    if (disposed || companyArrivalPage === route) return;
    if (goalDeparture && goalDeparture.route !== route) cancelGoalDeparture();
    companyArrival?.dispose();
    companyArrival = undefined;
    companyArrivalPage = undefined;
    companyWorkspace?.dispose();
    companyWorkspace = undefined;
    if (route !== exclusionsGoal) {
      exclusionsWorkspace?.dispose();
      exclusionsWorkspace = undefined;
      exclusionsGoal = undefined;
    }
    if (cvImport && cvImport.route !== route) closeCvImport();
    if (writingProfileReturn) {
      if (route.kind === 'profile') return;
      closeWritingProfile();
    }
    stopCaretCorrection?.();
    stopCaretCorrection = undefined;
    if (profileNotice && profileNotice.route !== route) { profileNotice.node.remove(); profileNotice = undefined; }
    if (route.kind !== 'profile') profileGoalReturn = undefined;
    if (route.kind !== 'editor') releaseOpeningKey();
    const entry = route.kind === 'detail' || route.kind === 'agent' || route.kind === 'agent-tool'
      || route.kind === 'personal-history-reply' || route.kind === 'goal-material-history' || isSettingsRoute(route) ? route.entry : undefined;
    const child = route.kind === 'verified-openings' || route.kind === 'agent-tool' ? route.child : undefined;
    if (mountedVerifiedChild !== child) {
      mountedVerifiedChild?.close();
      mountedVerifiedChild = child;
    }
    if (mountedEntry !== entry) {
      mountedEntry?.close();
      mountedEntry = entry;
    }
    const companyEntry = route.kind === 'followed-companies' ? route.child : undefined;
    if (mountedFollowedCompanies !== companyEntry) {
      mountedFollowedCompanies?.close();
      mountedFollowedCompanies = companyEntry;
    }
    const searchGoal = route.kind === 'detail' && route.state === 'ready' ? route.goal ?? null : null;
    if (searchGoal && searchGoal.id === mountedSearchGoal?.id && searchGoal.createdAt === mountedSearchGoal.createdAt) {
      if (route.kind === 'detail') mountGoalExclusions(route);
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
      if (live.textContent === 'Checking earlier goals…') announce('');
    }
    const active = doc.activeElement;
    let oldKey = active instanceof HTMLElement && content.contains(active) ? active.dataset.focus ?? null : null;
    const selection: Parameters<typeof restoreFocus>[1] = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement
      ? [active.selectionStart, active.selectionEnd, active.selectionDirection] : undefined;
    updateNavigation();
    if (historyReply && route.kind !== 'personal-history-reply') { historyReply.dispose(); historyReply = null; }
    if (priorHistory && route.kind !== 'prior-application-history') { priorHistory.dispose(); priorHistory = null; }
    if (route.kind === 'prior-application-history') {
      const page = route;
      priorHistory ??= mountPriorApplicationHistory(content, page.posting.reference, page.child, (restorePosting?: boolean) => {
        if (route !== page || !mayLeavePrivateExperience()) return;
        const entry = page.child?.returnToParent(restorePosting === true ? true : undefined);
        if (page.child && !entry) {
          // A withdrawn child cannot return its parent. Reopen through the saved goal.
          void openGoal(page.from.id, page.from.origin, 'campaign-shortlist-heading', page.from.expandedSources, { restoreHistoryAccess: true });
          return;
        }
        page.from.entry = entry;
        route = page.from;
        render('campaign-shortlist-heading', restorePosting === true ? { historyReturn: page.posting } : {});
      }, options.priorApplicationReports, options.retainedInvoke, options.previousReportSaves, campaignEmailHistory, {
        originalAcceptance: page.originalAcceptance,
        handoff: page.child && page.from.goal ? request => transferHistoryReply(page, request) : undefined,
      });
      offerApplicantSetup(page);
      return;
    }
    if (agentSession && route.kind !== 'agent') { agentSession.dispose(); agentSession = null; }
    if (agentTool && route.kind !== 'agent-tool') { agentTool.dispose(); agentTool = null; }
    if (companionSettings && route.kind !== 'browser-companion') { companionSettings.dispose(); companionSettings = null; }
    if (vacancySourceTrial && route.kind !== 'vacancy-sources') { vacancySourceTrial.dispose(); vacancySourceTrial = null; }
    if (connectionsMounted && route.kind !== 'connections') { connectionScreen.unmount(); connectionsMounted = false; }
    if (portalMounted && route.kind !== 'portal-passwords') { portalScreen.unmount(); portalMounted = false; }
    if (careerDocumentsMounted && route.kind !== 'career-documents') { careerDocumentsScreen.unmount(); careerDocumentsMounted = false; }
    if (writingPreferencesView && route.kind !== 'writing-preferences') { writingPreferencesView.dispose(); writingPreferencesView = null; }
    if (directionsMounted && route.kind !== 'directions') { directions.unmount(); directionsMounted = false; }
    if (inbox && route.kind !== 'inbox') { inbox.dispose(); inbox = null; }
    if (manualListings && route.kind !== 'listings') { manualListings.dispose(); manualListings = null; }
    if (applications && route.kind !== 'applications') { applications.dispose(); applications = null; }
    if (campaignActivity && route.kind !== 'campaign-activity') { campaignActivity.dispose(); campaignActivity = null; }
    if (route.kind !== 'goal-draft' && draftReview) {
      draftReview.dispose();
      draftReview = null;
    }
    if (profileMounted && route.kind !== 'profile') { profile.unmount(); profileMounted = false; }
    if (verifiedOpenings && route.kind !== 'verified-openings') { verifiedOpenings.dispose(); verifiedOpenings = null; }
    if (materialHistory && route.kind !== 'goal-material-history') { materialHistory.dispose(); materialHistory = null; }
    if (route.kind === 'verified-openings') {
      const page = route;
      if (!verifiedOpenings) {
        const reader = options.verifiedOpenings?.(page.goal, 'direct') ?? nativeVerifiedOpenings(page.child, options.retainedInvoke, false, true);
        const back = () => {
          if (route !== page) return;
          page.from.entry = page.child?.returnToParent();
          route = page.from;
          render(page.history ? 'verified-opening-history' : 'verified-openings');
        };
        verifiedOpenings = page.history
          ? mountVerifiedOpeningHistory(content, page.goal, reader?.history ?? reader?.assessment, 'Back to goal', back)
          : mountVerifiedOpenings(content, page.goal, reader, 'Back to goal', back, pendingAssessments(page.goal), verifiedEntryKey, {
            terms: page.searchTerms,
            reviewCompanies: page.child ? terms => openFollowedCompanies(undefined, { page, terms }) : undefined,
          });
        offerApplicantSetup(page);
      }
      return;
    }
    if (route.kind === 'followed-companies') {
      const shelf = `<section class="detail followed-companies" aria-labelledby="followed-companies-heading" aria-busy="${route.status === companyOpeningStatus}" data-focus-context>
        <h1 id="followed-companies-heading" tabindex="-1" data-focus="followed-companies-heading">Followed companies</h1>
        <p id="followed-companies-goal" class="followed-companies-goal">${escapeHtml(route.goal.title)}</p>
        <div id="followed-companies-answer" role="status" aria-live="off" aria-atomic="true"><p id="followed-companies-status" class="followed-companies-status">${escapeHtml(route.status)}</p></div>
        <div class="actions">${button(route.searchTerms === undefined ? 'Back to goal' : 'Back to search results', 'back-from-followed-companies', { secondary: true })}</div>
        <div data-followed-companies-workspace></div>
      </section>`;
      if (companyOpener) {
        retainFollowedCompaniesOpener(content, companyOpener);
        content.insertAdjacentHTML('beforeend', shelf);
      } else content.innerHTML = shelf;
      restoreFocus(focus ?? oldKey);
      return;
    }
    if (route.kind === 'goal-material-history') {
      const page = route;
      const { from } = page;
      materialHistory ??= mountGoalMaterialHistory(content, from.id, () => {
        if (route !== page) return;
        const retained = page.entry?.moveMaterials('return_to_goal');
        // Without a retained entry, history closed the previous one. A return must own a fresh one.
        if (!retained) { void openGoal(from.id, from.origin, 'open-material-history', from.expandedSources); return; }
        route = { ...from, entry: retained };
        render('open-material-history');
      }, options.careerDocumentsInvoke, page.letter, page.graphical, {
        workspace: cvDraftWorkspace, makeId, announce, writingPreferences, contactDetails: documentContact, appStatus: live, appStatusPublication: () => lastAppStatusPublication,
        correctSource(panel, onReturn) {
          const source = createCareerProfile({ adapter: options.profileAdapter, makeId, onBack: onReturn, returnTo: 'cv-wording', announce });
          source.mount(panel);
          return source;
        },
      }, !page.letter && !page.graphical);
      return;
    }
    if (route.kind === 'personal-history-reply') {
      const page = route;
      historyReply ??= mountPersonalHistoryReply(content, {
        ...page, adapter: agentAdapter, makeId,
        back: () => { if (route === page) backToOriginalHistory(page); },
      });
      return;
    }
    if (route.kind === 'agent') {
      if (!agentSession) {
        const session = route;
        const historyReturnPress = session.historyReturnPress; delete session.historyReturnPress;
        const mail = session.view.capturedMail;
        agentSession = mountAgentSession(content, {
          goal: session.goal, view: session.view, historyReturnPress, adapter: {
            ...agentAdapter, async read(id) {
              return session.entry ? session.entry.readAgent(() => agentAdapter.read(id)) : agentAdapter.read(id);
            },
          }, readChoices: readAgentChoices, makeId,
          profile, readBrowserListings: id => inboxApi.forGoal(id),
          returnCapturedMail: mail ? packet => {
            if (route !== session) return;
            const saved = mail.review.packet;
            if (mail.origin === 'goal') {
              const { id, origin, expandedSources } = session.from;
              void openGoal(id, origin, 'browser-documents', expandedSources, { resume: mail.review });
            } else if (mail.vacancy && saved.operation.vacancyId === mail.vacancy.id) {
              openAgentTool(session, {
                kind: 'packet', vacancyId: mail.vacancy.id, resume: mail.review,
                captured: { origin: 'agent', vacancy: mail.vacancy, packet },
              });
            }
          } : undefined,
          back: () => {
            const { id, origin, expandedSources } = session.from;
            if (route === session) void openGoal(id, origin, session.returnAction ?? 'open-agent', expandedSources);
          },
          connections: opener => { if (route === session) openSettings('connections', opener); },
          registerPacket: request => registerGoalPacket(session.goal.id, request),
          leave: (enter, opener, authority) => { if (route === session) leaveCurrentGoal(enter, opener, authority); },
          inbox: () => openAgentTool(session, { kind: 'browser-inbox' }),
          verifiedOpenings: applicantRecords ? () => openAgentTool(session, { kind: 'verified-openings' }) : undefined,
          verifiedOpeningHistory: applicantRecords && (options.verifiedOpenings || session.entry)
            ? () => openAgentTool(session, { kind: 'verified-opening-history' }) : undefined,
          online: () => openAgentTool(session, { kind: 'online-discovery' }),
          panta: () => openAgentTool(session, { kind: 'panta' }),
          assess: vacancyId => openAgentTool(session, { kind: 'assessment', vacancyId }),
          packet: (vacancyId, captured) => openAgentTool(session, { kind: 'packet', vacancyId, captured }),
          campaignPacket: () => openAgentTool(session, { kind: 'campaign-packet' }),
          vacancyCheck,
          gmailApprovals: () => openAgentTool(session, { kind: 'gmail-approvals' }),
        });
      }
      return;
    }
    if (route.kind === 'agent-tool') {
      if (!agentTool) agentTool = mountAgentTool(route,
        route.tool.kind === 'browser-inbox' ? takeOpeningPress(active) : undefined);
      if (route.tool.kind === 'verified-openings' || route.tool.kind === 'verified-opening-history') offerApplicantSetup(route);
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
      const page = route;
      if (!inbox) inbox = mountBrowserInbox(content, inboxApi, adapter, leaveListingRoute, takeOpeningPress(active), {
        get: id => adapter.get(id),
        openGoal: (goal, listing) => {
          if (route !== page) return;
          const from = page.from?.id === goal.id ? page.from : undefined;
          const expanded = [...new Set([...(from?.expandedSources ?? []), 'browser-shelf'])];
          const origin = from?.origin ?? (confirmed?.id === goal.id ? 'confirmed' : recent?.id === goal.id ? 'recent' : 'earlier');
          void openGoal(goal.id, origin, 'browser-documents', expanded, { linked: { goal, listing } });
        },
      }, browserAssignments);
      return;
    }
    if (route.kind === 'listings') {
      if (!manualListings) manualListings = mountManualListings(content, manualApi, adapter, leaveListingRoute, route.from?.goal ?? null, makeId, cvDraftWorkspace);
      return;
    }
    if (route.kind === 'applications') {
      if (!applications) applications = mountApplications(content, () => showToday('applications'), cvDraftWorkspace, sentApplicationRecords);
      return;
    }
    if (route.kind === 'campaign-activity') {
      campaignActivity ??= mountCampaignActivity(content, {
        activity, settings: activitySettings, discovery: onlineDiscovery, makeId, back: () => showToday('campaign-activity'),
        profile: options.profileAdapter,
        prepare: (goal, host, target, onBack) => {
          if (route.kind !== 'campaign-activity' || !content.contains(host) ||
              !('campaignId' in target) || target.goalId !== goal.id) throw new Error('Review unavailable');
          const origin = route;
          return mountCampaignPacketPicker(host, {
            goalId: goal.id, goalTitle: goal.title, target, onBack, announce, onImportCv: openCvImport, contactDetails: documentContact, appStatus: live, appStatusPublication: () => lastAppStatusPublication,
            call: options.careerDocumentsInvoke, cvDraftWorkspace, writingPreferences,
            onWritingCareerProfile(current, holdPreparation) {
              if (route === origin && host.isConnected && current()) {
                openCareerProfile(() => route === origin && host.isConnected && current(), 'writing-letter', holdPreparation);
              }
            },
          });
        },
      });
      return;
    }
    if (route.kind === 'goal-draft') {
      if (!draftReview) {
        draftReview = mountGoalDraftReview(
          content, options.draftAdapter ?? createDraftAdapter(), () => goToday('goal-draft'),
          id => { void openGoal(id, 'confirmed'); }, draftRequest, cvDraftWorkspace,
        );
      }
      return;
    }
    if (route.kind === 'profile') {
      if (!profileMounted) { content.replaceChildren(); profileMounted = true; profile.mount(content); }
      return;
    }
    if (route.kind === 'vacancy-sources') {
      const trial = route;
      vacancySourceTrial ??= mountVacancySourceTrial(content, {
        call: options.vacancySourceInvoke,
        back: () => {
          if (route !== trial) return;
          route = { ...trial, kind: 'settings' };
          render('open-vacancy-sources');
        },
      });
      return;
    }
    if (route.kind === 'writing-preferences') {
      if (!writingPreferences) return;
      const page = route;
      const returnToSettings = (restore: boolean) => {
        if (route !== page || disposed) return false;
        const ownsFocus = restore && !doc.hidden && doc.activeElement === doc.body;
        const position = ownsFocus ? undefined : captureDocumentScroll(doc);
        route = { ...page, kind: 'settings' };
        render(ownsFocus ? 'open-writing-preferences' : null, { preserveFocus: !ownsFocus });
        position?.restore();
        return true;
      };
      writingPreferencesView ??= mountWritingPreferences(content, {
        origin: 'settings', adapter: writingPreferences, makeOperationId: makeId, workspace: cvDraftWorkspace,
        onReturn: returnToSettings,
        onCareerProfile(restoreFocus) {
          if (!returnToSettings(restoreFocus)) return;
          const settings = route;
          openCareerProfile(() => route === settings, 'writing-settings');
        },
      });
      return;
    }
    if (route.kind === 'settings') {
      content.innerHTML = '<section class="detail"><h1 tabindex="-1" data-focus="settings-heading">Settings</h1><div class="actions form-actions">'
        + button('Connections', 'open-connections') + button('Portal passwords', 'open-portal-passwords')
        + button('Career documents', 'open-career-documents')
        + (writingPreferences ? button('Writing preferences', 'open-writing-preferences') : '')
        + button('Kareero Companion', 'open-browser-companion')
        + button('Vacancy sources', 'open-vacancy-sources')
        + button('Back', 'back-settings', { secondary: true }) + '</div></section>';
      if (!position.preserveFocus) restoreFocus(focus ?? 'settings-heading');
      return;
    }
    if (route.kind === 'today') {
      renderToday(content, { draft, recent, confirmed, earlier, todayRead, todayRetryVisible, notice });
      const identity = active instanceof HTMLElement ? active.dataset.goalId : null;
      if (identity && oldKey) {
        const same = Array.from(content.querySelectorAll<HTMLElement>('[data-goal-id]'))
          .find(control => control.dataset.goalId === identity && (!oldKey?.startsWith('earlier-goal-') || control.dataset.focus === oldKey));
        oldKey = same?.dataset.focus ?? (recent || confirmed ? 'toggle-earlier-goals' : 'create');
      }
    } else if (route.kind === 'editor') {
      if (draft) renderGoalEditor(content, draft, !!position.preserve);
    } else {
      content.innerHTML = detailMarkup(route);
    }
    if (searchGoal) {
      const place = (selector: string) => content.querySelector<HTMLElement>(selector)!;
      const registerPacket: RegisterGoalPacket = request => registerGoalPacket(searchGoal.id, request);
      const shortlist = place('.goal-shortlist');
      const origin = route;
      const returnedEntry = position.historyReturn && origin.kind === 'detail' ? origin.entry : undefined;
      if (origin.kind === 'detail') mountGoalExclusions(origin);
      campaignShortlist = mountCampaignShortlist(shortlist, searchGoal.id, options.readCampaignShortlist,
        (panel, row, back) => {
          if (origin.kind !== 'detail') throw new Error('Goal detail unavailable');
          return mountSessionPacket(panel, { kind: 'agent', from: origin, goal: searchGoal, view: {} }, back, row);
        }, true, !applicantRecords ? undefined : {
          goalTitle: searchGoal.title,
          returnTo: position.historyReturn,
          async takeReturnedSummary() {
            if (!returnedEntry || route !== origin || origin.kind !== 'detail' || origin.entry !== returnedEntry) return;
            const summary = await returnedEntry.takePersonalHistoryReturn();
            if (route === origin && origin.entry === returnedEntry) return summary;
          },
          open(posting) {
            if (route !== origin || origin.kind !== 'detail') return;
            leaveCurrentGoal(() => {
              if (route !== origin) return;
              const child = origin.entry?.openApplicationHistory(posting);
              route = priorHistoryRoute(rememberOpenSources(origin), posting, child);
              render();
            });
          },
        });
      const entry = place('.listing-entry');
      goalListings = mountGoalBrowserListings(place('.browser-shelf'), searchGoal.id, inboxApi, openInbox, entry, searchGoal.title,
        (review, stillHere, opener) => {
          if (route !== origin || origin.kind !== 'detail' || review.packet.operation.goalId !== searchGoal.id) return;
          openAgent(opener, false, () => {
            if (route !== origin || !stillHere?.()) return;
            return { capturedMail: { origin: 'goal', review } };
          });
        }, profile, registerPacket);
      goalManualListings = mountGoalManualListings(place('.manual-shelf'), searchGoal.id, manualApi,
        () => openListingRoute('listings'), entry, searchGoal.title, profile, registerPacket);
      vacancies = mountVacancySearch(place('.goal-panta'), searchGoal.id, options.vacancyAdapter,
        undefined, place('.panta-shelf'), mountedEntry,
        { goal: searchGoal, form: currentPantaForms.open(searchGoal) }, registerPacket);
      if (route.kind === 'detail') {
        const expanded = route.expandedSources ?? [];
        goalListings.setExpanded(expanded.includes('browser-shelf'));
        goalManualListings.setExpanded(expanded.includes('manual-shelf'));
        vacancies.setExpanded(expanded.includes('panta-shelf'));
      }
      schedule = mountLocalSearchSchedule(place('.local-search-schedule'), searchGoal, undefined, cvDraftWorkspace);
      mountedSearchGoal = searchGoal;
      search.mount(place('.goal-search-host'), searchGoal);
    }
    if (position.top !== undefined && doc.scrollingElement) doc.scrollingElement.scrollTop = position.top;
    const showProblem = route.kind === 'editor' && draft?.error?.field === focus;
    restoreFocus(focus ?? oldKey, focus ? undefined : selection, position.preserve, showProblem, position.fallback);
  }

  /** The button often rests on the lower edge of the window, and what it opened starts below it. */
  function revealEarlierGoals(paging: boolean) {
    const toggle = content.querySelector<HTMLElement>('[data-focus="toggle-earlier-goals"]');
    const active = doc.activeElement;
    // Some WebKit views leave the page itself focused after a pointer press on a button.
    if (!toggle || (active !== toggle && (paging || active !== doc.body))) return;
    const [first, ...others] = content.querySelectorAll<HTMLElement>('[data-saved-row], .earlier-actions > *');
    revealWorkspaceControl(toggle, first, others);
    reading.revealed();
  }

  async function loadEarlierGoals(afterGoalId?: string) {
    if (route.kind !== 'today' || earlier.state === 'loading') return;
    const sequence = ++earlierSequence;
    const owner = epoch;
    const before = afterGoalId ? earlier.goals : [];
    const key = (doc.activeElement as HTMLElement | null)?.dataset.focus;
    const initialFocus = focusVersion;
    earlier = { state: 'loading', goals: before, nextGoalId: afterGoalId ?? null, retrying: earlier.state === 'unavailable' };
    announce('Checking earlier goals…');
    render();
    revealEarlierGoals(!!afterGoalId);
    const stillReadingHere = reading.capture();
    let result;
    try { result = await adapter.listSavedGoals(afterGoalId); }
    catch { result = { ok: false as const, code: 'store_unavailable' as const }; }
    if (disposed || owner !== epoch || sequence !== earlierSequence || route.kind !== 'today') return;

    const loadedIds = new Set(before.map(({ id }) => id));
    const page = result.ok && !result.value.goals.some(({ id }) => loadedIds.has(id)) ? result.value : null;
    const retainsFocus = (doc.activeElement as HTMLElement | null)?.dataset.focus === key;
    const preserve = !retainsFocus || focusVersion !== initialFocus || !stillReadingHere();
    if (!page) {
      earlier.state = 'unavailable';
      render(retainsFocus && key === 'load-earlier-goals' ? 'retry-earlier-goals' : null, { preserve });
      if (!preserve) revealEarlierGoals(!!afterGoalId);
      announce('Can’t check earlier goals right now.');
      return;
    }
    earlier = { state: 'ready', goals: [...before, ...page.goals], nextGoalId: page.nextGoalId };
    const count = earlier.goals.filter(goal => isEarlierGoal(goal.id, recent, confirmed)).length;
    announce(count === 1 ? 'One earlier goal shown.' : count || page.nextGoalId ? count + ' earlier goals shown.' : 'No earlier goals to open.');
    const added = page.goals.find(({ id }) => isEarlierGoal(id, recent, confirmed));
    const fromPageControl = key === 'load-earlier-goals' || key === 'retry-earlier-goals';
    render(retainsFocus && fromPageControl ? (added ? earlierGoalFocus(added.id) : 'toggle-earlier-goals') : null, { preserve });
    if (!preserve) revealEarlierGoals(!!afterGoalId);
  }

  async function loadToday() {
    const seq = ++todaySequence;
    const owner = epoch;
    const retryFocusVersion = focusVersion;
    const retrying = todayRead === 'unavailable';
    if (retrying) announce('Checking saved goals…');
    todayInFlightEpoch = owner;
    todayRead = 'loading';
    render();
    const stillReadingHere = reading.capture();
    let result;
    try { result = await adapter.today(); } catch { result = { ok: false as const, code: 'store_unavailable' as const }; }
    if (disposed || seq !== todaySequence || owner !== epoch || route.kind !== 'today') return;
    todayInFlightEpoch = null;
    if (result.ok) { recent = result.value; todayRead = 'ready'; todayRetryVisible = false; }
    else { todayRead = 'unavailable'; todayRetryVisible = true; }
    const active = doc.activeElement as HTMLElement | null;
    const retryOwnedFocus = active?.dataset.focus === 'retry-today';
    const nextFocus = result.ok && retryOwnedFocus ? (draft ? 'resume' : recent ? 'open-recent' : confirmed ? 'open-confirmed' : 'create') : null;
    render(nextFocus, { preserve: !stillReadingHere() || focusVersion !== retryFocusVersion });
    if (!result.ok) announce('Can’t check saved goals right now.');
    else if (retrying) announce(recent ? 'Most recent goal, ' + recent.title + '.'
      : confirmed ? 'No recent goal was returned. Your confirmed goal is still here.' : 'No saved goals yet.');
    if (refreshAfterToday) { refreshAfterToday = false; void loadToday(); }
  }

  function cancelGoalDeparture() {
    const active = goalDeparture;
    goalDeparture = undefined;
    active?.lifetime.abort();
  }

  function registerGoalPacket(goalId: string, request: PacketDepartureRequest) {
    cancelGoalDeparture();
    goalPackets.set(request, goalId);
    return {
      changed() { if (goalPackets.has(request)) cancelGoalDeparture(); },
      dispose() { if (goalPackets.delete(request)) cancelGoalDeparture(); },
    };
  }

  function mayLeavePrivateExperience() {
    if (route.kind === 'followed-companies') return companyWorkspace?.mayLeave() ?? true;
    if (route === exclusionsGoal) return exclusionsWorkspace?.mayLeave() ?? true;
    if (route.kind === 'prior-application-history') return priorHistory?.mayLeave() ?? true;
    return true;
  }

  function leaveCurrentGoal(enter: () => void,
    opener = doc.activeElement instanceof HTMLElement && root.contains(doc.activeElement) ? doc.activeElement : null,
    authority?: { signal: AbortSignal; current(): boolean; verify(): Promise<boolean> },
    leavesGoal = false) {
    for (const press of goalDepartureKeys.values()) {
      if (press.start.target === opener && !press.start.defaultPrevented) press.departure = true;
    }
    if (goalDeparture && goalDeparture.route === route && goalDeparture.opener === opener) {
      // Choosing the same exit again returns to the question already asked.
      for (const wording of wordingDepartures) wording.showChoice(goalDeparture.lifetime.signal);
      return;
    }
    cancelGoalDeparture();
    if (!mayLeavePrivateExperience()
      || route.kind === 'agent' && agentSession?.canLeave(opener) === false
      || route.kind === 'personal-history-reply' && historyReply?.canLeave() === false) return;
    if (authority?.signal.aborted) return;
    const attempt = { route, opener, lifetime: new AbortController() };
    goalDeparture = attempt;
    authority?.signal.addEventListener('abort', () => {
      if (goalDeparture === attempt) cancelGoalDeparture();
    }, { once: true, signal: attempt.lifetime.signal });
    const sequence = epoch;
    const goalId = route.kind === 'detail' && route.state === 'ready' ? route.id
      : route.kind === 'agent' ? route.goal.id : route.kind === 'agent-tool' ? route.from.goal.id : null;
    const requests = [...goalPackets].filter(([, owner]) => owner === goalId).map(([request]) => request);
    const approvals: PacketDepartureApproval[] = [];
    const wording = [...wordingDepartures];
    const wordingApprovals: CvWordingDepartureApproval[] = [];
    const current = () => goalDeparture === attempt && !disposed && route === attempt.route && epoch === sequence
      && (!opener || opener.isConnected && root.contains(opener)) && approvals.every(approval => approval.current())
      && wordingDepartures.size === wording.length && wording.every(owner => wordingDepartures.has(owner))
      && wordingApprovals.every(approval => approval.current())
      && (!authority || authority.current());
    function checkPackets(index = 0): boolean | Promise<boolean> {
      for (; index < requests.length; index++) {
        if (!current()) return false;
        const approval = requests[index](attempt.lifetime.signal, opener, leavesGoal);
        if (!approval) return false;
        if (approval instanceof Promise) return approval.then(answer => {
          if (!answer || !current() || !answer.current()) return false;
          approvals.push(answer);
          return checkPackets(index + 1);
        });
        approvals.push(approval);
      }
      return current();
    }
    function checkWording(index = 0): boolean | Promise<boolean> {
      if (!current()) return false;
      if (index === wording.length) return mountedSearchGoal ? search.beforeLeave() : true;
      const check = (approval: CvWordingDepartureApproval | false) => {
        if (!approval || !current() || !approval.current()) return false;
        wordingApprovals.push(approval);
        return checkWording(index + 1);
      };
      const approval = wording[index].approve(attempt.lifetime.signal);
      return approval instanceof Promise ? approval.then(check) : check(approval);
    }
    const finish = (allowed: boolean) => {
      if (goalDeparture !== attempt) return;
      const canLeave = allowed && approvals.length === requests.length && wordingApprovals.length === wording.length && current()
        && (route.kind !== 'agent' || agentSession?.canLeave(opener) !== false)
        && (route.kind !== 'personal-history-reply' || historyReply?.canLeave() !== false)
        && mayLeavePrivateExperience();
      cancelGoalDeparture();
      if (canLeave) enter();
    };
    try {
      const checked = checkPackets();
      if (authority && requests.length) {
        // A packet approval does not authorize departure unless the original
        // attachment return remains available.
        void Promise.resolve(checked)
          .then(allowed => allowed && current() && authority.verify())
          .then(verified => verified && checkWording())
          .then(finish, () => finish(false));
      } else {
        const decision = typeof checked === 'boolean' ? checked && checkWording()
          : checked.then(allowed => allowed && checkWording());
        if (typeof decision === 'boolean') finish(decision);
        else void decision.then(finish, () => finish(false));
      }
    } catch { finish(false); }
  }

  function openInbox(opener?: HTMLButtonElement) { openListingRoute('inbox', opener); }

  function rememberOpenSources(detail: Detail): Detail {
    const expandedSources = ['browser-shelf', 'manual-shelf', 'panta-shelf'].filter(name =>
      content.querySelector('.' + name + ' .saved-group > button')?.getAttribute('aria-expanded') === 'true');
    return { ...detail, expandedSources };
  }

  function openListingRoute(kind: ListingRoute['kind'], opener?: HTMLButtonElement) {
    const previous = route;
    if (previous.kind !== 'today' && previous.kind !== 'detail') return;
    leaveCurrentGoal(() => {
      epoch++;
      refreshAfterToday = false;
      route = { kind, from: previous.kind === 'detail' ? rememberOpenSources(previous) : null };
      render();
    }, opener, undefined, true);
  }

  function leaveListingRoute(exit?: HTMLButtonElement) {
    if (route.kind !== 'inbox' && route.kind !== 'listings') return;
    const press = route.kind === 'inbox' && !route.from && exit && exit === doc.activeElement && inboxExitPress
      && inboxExitPress.start.target === exit && !inboxExitPress.start.defaultPrevented ? inboxExitPress : undefined;
    inboxExitPress = undefined;
    if (route.from) {
      const control = route.kind === 'inbox' ? 'review-inbox' : 'add-listing';
      void openGoal(route.from.id, route.from.origin, control, route.from.expandedSources);
    } else {
      showToday(route.kind);
      const restored = content.querySelector<HTMLButtonElement>('[data-action="browser-inbox"]');
      if (press && restored && restored === doc.activeElement) {
        returnedInboxPress = { key: listingEnterKey(press.start), modifierChanged: press.modifierChanged, control: restored };
      }
    }
  }

  function openFollowedCompanies(opener?: HTMLButtonElement, reopening?: { page: VerifiedOpeningsRoute; terms: string }) {
    if (reopening && (route !== reopening.page || reopening.page.history)) return;
    const from = reopening?.page.from ?? route;
    if (from.kind !== 'detail' || from.state !== 'ready' || !from.goal) return;
    const goal = from.goal;
    const active = doc.activeElement;
    const initialFocus = focusVersion;
    const stillReading = reading.capture();
    leaveCurrentGoal(() => {
      const owns = focusVersion === initialFocus && doc.activeElement === active && stillReading() &&
        !doc.hidden && doc.hasFocus();
      epoch++;
      const parent = reopening ? { ...from, entry: reopening.page.child?.returnToParent() } : rememberOpenSources(from);
      const child = parent.entry?.openFeature('followed_companies');
      const heldStatus = companyEntryUnavailable;
      const page: FollowedCompaniesRoute = {
        kind: 'followed-companies', from: parent, goal, child, searchTerms: reopening?.terms,
        status: child ? companyOpeningStatus : heldStatus,
      };
      const wrapper = active instanceof HTMLButtonElement && active.matches('[data-action="open-followed-companies"]')
        ? active.closest<HTMLElement>('.goal-workspace') : null;
      const opener = owns && doc.getSelection()?.isCollapsed !== false && active instanceof HTMLButtonElement
        && wrapper?.parentElement === content ? { control: active, wrapper } : undefined;
      route = page;
      render(null, {}, opener);
      if (opener) {
        opener.control.getBoundingClientRect();
        reading.trackFocus(opener.control);
      }
      const arrival = mountFollowedCompaniesArrival(content, owns, companyEntryKey, reading.capture(),
        () => restoreFocus('followed-companies-heading'), opener);
      companyArrival = arrival;
      companyArrivalPage = page;
      function showStatus(status: string, more?: () => void) {
        if (disposed || route !== page) return;
        page.status = status;
        arrival.settle(status, more);
      }
      let retired = false;
      let entryHeld = false;
      // The entry could not be opened. Say what is missing when the profile is the reason.
      function holdEntry() {
        if (!readApplicantProfile) { showStatus(heldStatus); return; }
        if (entryHeld) return;
        entryHeld = true;
        void applicantProfileProblem(readApplicantProfile).then(problem => {
          if (disposed || route !== page) return;
          showStatus(problem ?? heldStatus);
          if (problem) {
            content.querySelector('#followed-companies-answer')?.after(applicantSetupAction(doc, openApplicantSetup));
          }
        });
      }
      const currentCompanyVisit = () => !disposed && route === page && !retired;
      const retireVisit = () => {
        if (!currentCompanyVisit()) return;
        retired = true;
        const workspace = content.querySelector<HTMLElement>('[data-followed-companies-workspace]');
        if (!companyWorkspace && !workspace?.childElementCount) { holdEntry(); return; }
        let restoreBack = workspace?.contains(doc.activeElement);
        // Words which were not saved stay on the page until the person leaves.
        if (companyWorkspace?.close(!!restoreBack && !doc.hidden)) {
          restoreBack = false;
        } else {
          companyWorkspace?.dispose();
          companyWorkspace = undefined;
          workspace?.replaceChildren();
        }
        page.status = heldStatus;
        content.querySelector('.followed-companies')?.removeAttribute('aria-busy');
        const answer = content.querySelector<HTMLElement>('#followed-companies-answer');
        const status = content.querySelector<HTMLElement>('#followed-companies-status');
        answer?.setAttribute('role', 'status');
        answer?.setAttribute('aria-live', 'polite');
        if (status) status.textContent = heldStatus;
        if (restoreBack && !doc.hidden) {
          content.querySelector<HTMLButtonElement>('[data-action="back-from-followed-companies"]')?.focus();
        }
      };
      if (!child) { holdEntry(); return; }
      const native = createFollowedCompaniesNative(child, options.retainedInvoke, retireVisit,
        officialCompanyChecks, officialCompanyWebsites, !!openApplicationInvoke);
      const openApplication = openApplicationInvoke && createOpenApplicationNative(child, openApplicationInvoke, retireVisit);
      const companyNote = privateCompanyNotes
        ? createCompanyNotePort(options.retainedInvoke ?? invoke, work => child.useCurrent(work), doc, retireVisit)
        : undefined;
      const priorities = companyPrioritiesInvoke && {
        create: createCompanyPrioritiesNative(child, companyPrioritiesInvoke, retireVisit),
        goalDetail: [page.goal.aim, 'Saved on this device · ' + savedTime(page.goal.createdAt)].filter(Boolean).join(' · '),
      };
      const openShelf = (shelf: Extract<CompanyShelf, { status: 'first_review' | 'empty' | 'available' }>) => {
        const workspace = content.querySelector<HTMLElement>('[data-followed-companies-workspace]');
        if (!workspace || !currentCompanyVisit()) return;
        companyWorkspace = mountFollowedCompanies(workspace, shelf, native, page.goal.title, currentCompanyVisit,
          options.employerExclusion?.forSavedCompany(child), openApplication, companyNote, priorities, openCvImport);
        showStatus(shelf.status === 'available' ? 'Choose a company to view its saved evidence.'
          : 'You can follow a company for this goal.');
      };
      void native.readShelf().then(result => {
        if (!currentCompanyVisit()) return;
        if (!result) { holdEntry(); return; }
        if (result.status === 'unavailable') { showStatus(companyRecordsUnavailable); return; }
        if (!isStoppedShelf(result)) { openShelf(result); return; }
        const stopped = stoppedFollowedCompanies({ content, shelf: result, native, current: currentCompanyVisit,
          open: openShelf, remember: status => { page.status = status; } });
        showStatus(stopped.status, stopped.show);
      }, holdEntry);
    }, opener);
  }

  function returnFromFollowedCompanies() {
    if (route.kind !== 'followed-companies' || !mayLeavePrivateExperience()) return;
    const { from, child, searchTerms, goal } = route;
    const entry = child ? child.returnToParent() : from.entry;
    epoch++;
    if (searchTerms !== undefined) {
      route = { kind: 'verified-openings', from: { ...from, entry }, goal, history: false, searchTerms,
        child: entry?.openFeature('verified_openings') };
      render();
      return;
    }
    route = { ...from, entry };
    render('open-followed-companies');
  }

  function priorHistoryRoute(from: Detail, posting: SelectedHistoryPosting, opening?: PriorHistoryChild,
    originalAcceptance?: string): PriorHistoryRoute {
    let owned = opening;
    let closed = false;
    const child: PriorHistoryChild | undefined = opening && {
      feature: 'prior_application_history',
      async useCurrent(work) { return owned?.useCurrent(work) ?? null; },
      returnToParent(personalHistory) {
        const previous = owned;
        owned = undefined;
        return previous?.returnToParent(personalHistory);
      },
      close() {
        closed = true;
        owned?.close();
        owned = undefined;
      },
    };
    return {
      kind: 'prior-application-history', from, posting, child, originalAcceptance,
      restoreChild(next) {
        if (closed) { next?.close(); return; }
        owned?.close();
        owned = next;
      },
    };
  }

  function freshHistoryEntry(from: Detail, posting: SelectedHistoryPosting) {
    const opening = openPersonGoal(from.id, options.retainedInvoke, true);
    // The exact posting read also checks the saved goal title. Retire a failed
    // opening through its child when the History visit is closed.
    void opening.goal.catch(() => {});
    return opening.entry.openApplicationHistory(posting);
  }

  async function transferHistoryReply(page: PriorHistoryRoute, request: Parameters<HistoryReplyHandoff>[0]):
    ReturnType<HistoryReplyHandoff> {
    const { reference, replies, signal } = request;
    const goal = page.from.goal;
    if (route !== page || disposed || signal.aborted || !page.child || !goal) return 'unavailable';
    const hold = request.begin();
    if (hold) return { hold };
    const parent = page.child.returnToParent();
    const entry = parent?.move('enter_person_agent');
    if (!entry) {
      parent?.close();
      return 'unavailable';
    }
    let retired = false;
    const recover = () => {
      if (retired) return;
      retired = true;
      entry.close();
      if (route === page && !disposed) page.restoreChild(freshHistoryEntry(page.from, page.posting));
    };
    signal.addEventListener('abort', recover, { once: true });
    try {
      const snapshot = await entry.takeRetainedAgentSession();
      if (signal.aborted || route !== page || disposed) { recover(); return 'unavailable'; }
      const application = snapshot && matchPersonalHistoryReply(snapshot, goal, page.posting, reference, replies);
      if (!snapshot || !application) { recover(); return 'unavailable'; }
      signal.removeEventListener('abort', recover);
      epoch++;
      route = { kind: 'personal-history-reply', from: page.from, goal, entry, posting: page.posting, reference, snapshot, application };
      render();
      return 'moved';
    } finally {
      signal.removeEventListener('abort', recover);
    }
  }

  function backToOriginalHistory(page: HistoryReplyRoute) {
    const child = freshHistoryEntry(page.from, page.posting);
    epoch++;
    route = priorHistoryRoute(page.from, page.posting, child, page.reference);
    render();
  }

  function openAgent(opener: HTMLButtonElement, directSearch = false, prepare?: () => AgentView | undefined) {
    const from = route;
    if (from.kind !== 'detail' || from.state !== 'ready' || !from.goal) return;
    const goal = from.goal;
    leaveCurrentGoal(() => {
      const openingPress = directSearch ? takeOpeningPress(opener) : undefined;
      const held = directSearch ? [...goalDepartureKeys.values()]
        .filter(press => press.departure && press.start.key === 'Enter').map(press => press.start) : [];
      if (openingPress && !held.includes(openingPress.start)) held.push(openingPress.start);
      const view: AgentView | undefined = prepare ? prepare() : directSearch ? {
        openSavedSearch: true, savedSearchOpeningPress: held,
      } : {};
      if (!view || from !== route) return;
      epoch++;
      route = {
        kind: 'agent', from: rememberOpenSources(from), goal, view,
        returnAction: directSearch ? 'open-saved-search' : undefined,
        entry: from.entry?.move('enter_person_agent'),
      };
      render();
    }, opener);
  }

  function agentToolEntry(entry: RetainedSearchEntry | undefined, tool: AgentTool) {
    if (materialsNavigationEnabled()) {
      if (tool.kind === 'campaign-packet') return entry?.moveMaterials('open_documents');
      if (tool.kind === 'online-discovery') return entry?.moveMaterials('open_discovery');
    }
    return entry?.move(tool.kind === 'panta' ? 'enter_agent_panta_search' : 'suspend_person_agent_view');
  }

  function openAgentTool(from: AgentRoute, tool: AgentTool) {
    if (route !== from) return;
    epoch++;
    route = tool.kind === 'verified-openings' || tool.kind === 'verified-opening-history'
      ? { kind: 'agent-tool', from, tool, child: from.entry?.openFeature('verified_openings') }
      : { kind: 'agent-tool', from, tool, entry: agentToolEntry(from.entry, tool) };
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
        if (materialsNavigationEnabled()) {
          if (origin.kind === 'detail' || origin.kind === 'agent-tool') from.entry = origin.entry?.move('enter_person_agent');
        }
        route = from;
        render();
        doc.getElementById('agent-applications')?.focus();
      };
      // It removes this application and any one it covers, so it asks like the other exits.
      leaveCurrentGoal(handback);
    }
    return mountCampaignPacketPicker(host, {
      goalId: from.goal.id, goalTitle: from.goal.title, target, onBack, announce, onImportCv: openCvImport, contactDetails: documentContact, appStatus: live, appStatusPublication: () => lastAppStatusPublication, call: options.careerDocumentsInvoke, cvDraftWorkspace,
      writingPreferences,
      onWritingCareerProfile(current, holdPreparation) {
        if (route === origin && host.isConnected && current()) {
          openCareerProfile(() => route === origin && host.isConnected && current(), 'writing-letter', holdPreparation);
        }
      },
      onLetterHistory(anchor) {
        if (route !== origin || from.from.id !== from.goal.id) return;
        const initialFocus = doc.activeElement;
        leaveCurrentGoal(() => {
          epoch++;
          const letter = { ...anchor, focusOnMount: doc.hasFocus() && doc.activeElement === initialFocus };
          route = { kind: 'goal-material-history', from: from.from, letter,
            entry: (origin.kind === 'detail' || origin.kind === 'agent-tool') ? origin.entry?.moveMaterials('open_history') : undefined };
          render();
        });
      },
      onGraphicalHistory(file) {
        if (route !== origin || disposed || from.from.id !== from.goal.id || file.goalId !== from.goal.id ||
            !isGoalId(file.requestId) || (file.reviewDigest !== null && !/^[a-f0-9]{64}$/u.test(file.reviewDigest))) return;
        const initialFocus = doc.activeElement, initialFocusVersion = focusVersion;
        const reference = structuredClone(file);
        leaveCurrentGoal(() => {
          if (route !== origin || disposed) return;
          epoch++;
          const graphical = { ...reference, focusOnMount: doc.hasFocus() && !!initialFocus && host.contains(initialFocus) &&
            doc.activeElement === initialFocus && initialFocusVersion === focusVersion };
          route = { kind: 'goal-material-history', from: from.from, graphical,
            entry: (origin.kind === 'detail' || origin.kind === 'agent-tool') ? origin.entry?.moveMaterials('open_history') : undefined };
          render();
        });
      },
      correctSource(panel, onReturn) {
        const source = createCareerProfile({ adapter: options.profileAdapter, makeId, onBack: onReturn, returnTo: 'cv-wording', announce });
        source.mount(panel);
        return source;
      },
      onReviewEmail: reviewCampaignEmail,
      mountDelivery: (panel, receipt, backToPacket) => mountBrowserFormPage(panel, receipt, backToPacket, reviewCampaignEmail),
    });
  }

  /** The browser form page of saved documents, with the ways back which `back` and `reviewEmail` lead. */
  function mountBrowserFormPage(panel: HTMLElement, receipt: PacketReceipt, back: () => void,
    reviewEmail: (packet: PacketReceipt) => void, backLabel?: string): Mounted {
    let view: Mounted;
    // The browser form page of these documents, or of other saved documents with the way back.
    const showDelivery = (shown = receipt) => {
      view = mountApplicationDelivery(panel, {
        packet: shown, deliver: applicationDelivery, announce, makeId, workspace: cvDraftWorkspace,
        vacancyCheck, ways: applicationWays,
        onBack: shown === receipt ? back : () => { view.dispose(); showDelivery(); },
        backLabel: shown === receipt ? backLabel : undefined,
        openOtherForm: showOtherForm,
        onReviewEmail: () => reviewEmail(shown),
        onSetup: () => {
          view.dispose();
          view = mountCompanionSetup(panel, companionSetup, () => { view.dispose(); showDelivery(shown); }, announce);
        },
      });
    };
    let closed = false;
    // False when those documents cannot be read, which this page then says.
    async function showOtherForm(operation: PacketOperation) {
      const current = view;
      const other = await readSavedDocuments(operation);
      if (closed || view !== current) return true;
      if (!other) return false;
      view.dispose();
      showDelivery(other);
      return true;
    }
    showDelivery();
    return { dispose() { closed = true; view.dispose(); } };
  }

  /** The saved documents which a browser form was made from, or null when they cannot be read. */
  async function readSavedDocuments(operation: PacketOperation): Promise<PacketReceipt | null> {
    try {
      const reply = await (options.careerDocumentsInvoke ?? invoke)('check_campaign_document_packet',
        { input: { operation } }) as { outcome?: string; receipt?: PacketReceipt };
      return reply.outcome === 'observed' && reply.receipt?.binding.campaignId ? reply.receipt : null;
    } catch { return null; }
  }

  const sentApplicationRecords: SentApplicationRecords = {
    open(record, opener) {
      if (record.listed === 'goal_applications') {
        openGoalAgent(record.goalId, { returnFocus: 'application-' + record.applicationId }, opener);
      } else if (record.listed === 'gmail_approvals') {
        openGoalAgent(record.goalId, {}, opener, session => openAgentTool(session, { kind: 'gmail-approvals' }));
      }
    },
    openImportedHistory(opener) {
      const from = route;
      if (from.kind !== 'applications') return;
      leaveCurrentGoal(() => {
        epoch++;
        route = { kind: 'career-documents', from, focus: null, direct: true };
        render();
        content.querySelector<HTMLElement>('[data-history-draft-focus="heading"]')?.focus();
      }, opener);
    },
    async readForm(packet) {
      const receipt = await readSavedDocuments(packet);
      return receipt && ((host, back) => mountBrowserFormPage(host, receipt, back, saved => {
        const { campaignId, assessmentId, selection, source } = saved.binding;
        openGoalAgent(selection.goalId, { campaignMail: {
          packet: { campaignId: campaignId!, assessmentId, operation: saved.operation }, title: source.listingTitle,
        } }, undefined);
      }, 'Back to applications'));
    },
  };

  function mountAgentTool(page: AgentToolRoute, openingPress?: ListingEnterPress): Mounted {
    const { from, tool } = page;
    function back(action?: AgentAction, mail?: AgentView['capturedMail']) {
      if (route !== page) return;
      if (action) from.view.handback = action;
      if (mail) from.view.capturedMail = mail;
      from.view.returnPacketVacancy = !mail && tool.kind === 'packet' ? tool.captured?.vacancy : undefined;
      if (tool.kind === 'verified-opening-history') {
        const press = page.historyBackPress; page.historyBackPress = undefined;
        if (press && !press.start.defaultPrevented && press.start.target === page.historyBack && doc.activeElement === page.historyBack) {
          from.historyReturnPress = press;
        }
      }
      from.entry = tool.kind === 'verified-openings' || tool.kind === 'verified-opening-history'
        ? page.child?.returnToParent() : page.entry?.move('enter_person_agent');
      from.view.returnFocus = mail ? undefined : {
        'verified-openings': 'verified-openings', 'verified-opening-history': 'verified-opening-history', panta: 'search-panta', 'browser-inbox': 'source-inbox', 'online-discovery': 'source-online',
        assessment: 'open-assessment', packet: 'open-packet', 'campaign-packet': 'open-campaign-packet',
        'gmail-approvals': 'open-gmail-approvals',
      }[tool.kind];
      epoch++;
      route = from;
      render();
    }
    if (tool.kind === 'verified-openings' || tool.kind === 'verified-opening-history') {
      const reader = options.verifiedOpenings?.(from.goal, 'agent') ?? nativeVerifiedOpenings(page.child, options.retainedInvoke, false, true);
      if (tool.kind === 'verified-opening-history') {
        const history = mountVerifiedOpeningHistory(content, from.goal, reader?.history ?? reader?.personalAssessment ?? reader?.assessment, 'Back to agent session', () => back());
        page.historyBack = Array.from(content.querySelectorAll('button')).find(node => node.textContent === 'Back to agent session');
        return history;
      }
      return mountVerifiedOpenings(content, from.goal, reader, 'Back to agent session', () => back(), pendingAssessments(from.goal), verifiedEntryKey);
    }
    if (tool.kind === 'online-discovery') return mountOnlineDiscovery(content, {
      goal: from.goal, service: onlineDiscovery, makeId, back,
      profile: options.profileAdapter, readShortlist: options.readCampaignShortlist,
      workspace: cvDraftWorkspace, kept: keptSearch(from.goal.id),
      openPacket: (host, row, onBack) => {
        // A row opened while another stays mounted beneath it shares that row's documents entry, which the one beneath returns.
        if (!materialsNavigationEnabled() || page.documentPacket) return mountSessionPacket(host, from, onBack, row);
        const owner = page.entry?.moveMaterials('open_documents');
        page.entry = owner;
        page.documentPacket = true;
        mountedEntry = owner;
        const returnFromPacket = () => {
          if (route !== page || !page.documentPacket || page.entry !== owner) return false;
          page.documentPacket = false;
          page.entry = owner?.moveMaterials('return_to_discovery');
          mountedEntry = page.entry;
          return true;
        };
        const packet = mountSessionPacket(host, from, () => { if (returnFromPacket()) onBack(); }, row);
        return { dispose() { returnFromPacket(); packet.dispose(); } };
      },
      connections: () => { if (route === page) openSettings('connections'); },
    });
    if (tool.kind === 'gmail-approvals') return mountCampaignGmailMandate(content, {
      goal: from.goal, readChoices: readAgentChoices, makeId, back: () => back(), call: options.careerDocumentsInvoke,
      workspace: cvDraftWorkspace,
    });
    if (tool.kind === 'campaign-packet') return mountSessionPacket(content, from, () => back());
    const registerPacket: RegisterGoalPacket = request => registerGoalPacket(from.goal.id, request);
    if (tool.kind === 'browser-inbox') return mountBrowserInbox(content, inboxApi, {
      sessionGoalId: from.goal.id, get: id => adapter.get(id),
    }, () => back(), openingPress, { get: id => adapter.get(id), profile, registerPacket }, browserAssignments);

    const panel = doc.createElement('section');
    panel.className = 'detail';
    panel.innerHTML = button('Back to agent session', 'back-agent-tool', { secondary: true });
    const child = doc.createElement('div');
    panel.append(child);
    content.replaceChildren(panel);
    const backControl = panel.querySelector<HTMLButtonElement>('[data-action="back-agent-tool"]')!;
    // A question about unsaved work names this exit's destination: the session of the same goal.
    backControl.dataset.returnsTo = 'agent-session';
    let returnFromTool = () => back();
    backControl.addEventListener('click', () => returnFromTool());
    backControl.focus();
    // An application opened inside the search may hold typed answers, so this exit asks like the others.
    if (tool.kind === 'panta') returnFromTool = () => leaveCurrentGoal(() => back(), backControl);
    if (tool.kind === 'panta') return mountVacancySearch(child, from.goal.id, options.vacancyAdapter, {
      initial: 'brief',
      onUseSaved: item => {
        if (item.goalId === from.goal.id) back({ kind: 'record_vacancy_search', vacancyId: item.vacancyId });
      },
    }, undefined, page.entry, { goal: from.goal, form: currentPantaForms.open(from.goal) }, registerPacket);
    const scope = { goalId: from.goal.id, vacancyId: tool.vacancyId };
    const captured = tool.kind === 'packet' ? tool.captured : undefined;
    const mail = captured && ((review: CapturedAttachments, current?: () => boolean) => {
      if (route !== page || !current?.() || from.view.handback || from.view.capturedMail) return;
      const { operation } = review.packet;
      if (operation.goalId !== scope.goalId || operation.vacancyId !== scope.vacancyId
          || captured.vacancy.id !== scope.vacancyId) return;
      back(undefined, { origin: 'agent', review, vacancy: captured.vacancy });
    });
    if (tool.kind === 'assessment') {
      // The form may hold typed excerpts, so this exit asks like the others.
      returnFromTool = () => leaveCurrentGoal(() => back(), backControl);
      return mountVacancyAssessment(child, scope, () => back(), undefined,
        { register: registerPacket, backTo: 'the agent session' });
    }
    const packet = mountApplicationPacket(child, scope, () => back(), undefined, item => {
      if (item.operation.goalId === scope.goalId && item.operation.vacancyId === scope.vacancyId) {
        back({ kind: 'use_reviewed_packet', vacancyId: scope.vacancyId, packetOperationId: item.operation.operationId });
      }
    }, tool.captured && { ...tool.captured, goalTitle: from.goal.title }, mail, tool.resume, profile, backControl,
      { register: registerPacket });
    returnFromTool = () => packet.requestBack(backControl);
    return packet;
  }

  function openSettings(kind: SettingsRoute['kind'] = 'settings', opener?: HTMLButtonElement) {
    if (isSettingsRoute(route)) {
      // Career documents opened from another page stands outside Settings, so Settings opens from it too.
      const page = route;
      if (page.kind === 'career-documents' && page.direct) leaveCurrentGoal(() => {
        epoch++;
        route = { ...page, kind, direct: kind === 'connections', focus: null };
        render('settings-heading');
      }, opener, undefined, true);
      return;
    }
    const companyPage = route.kind === 'followed-companies';
    const from = route.kind === 'followed-companies' ? route.from : route;
    const active = doc.activeElement;
    // A pointer can open Settings without focusing its button first.
    const focus = companyPage ? 'open-followed-companies'
      : from.kind === 'agent' && kind === 'settings' ? 'nav-settings'
      : active instanceof HTMLElement ? active.dataset.focus ?? null : null;
    leaveCurrentGoal(() => {
      epoch++;
      refreshAfterToday = false;
      if (from.kind === 'verified-openings') {
        // Settings abandons the child. Back reopens its owning goal through the normal native entry.
        route = { kind, from: from.from, focus: from.history ? 'verified-opening-history' : 'verified-openings', direct: kind === 'connections' };
        render('settings-heading');
        return;
      }
      if (from.kind === 'agent-tool' && (from.tool.kind === 'verified-openings' || from.tool.kind === 'verified-opening-history')) {
        const parent = from.child?.returnToParent();
        const entry = parent?.move('suspend_person_agent_view');
        route = { kind, from: from.from, focus: from.tool.kind, entry, direct: kind === 'connections' };
        render('settings-heading');
        return;
      }
      const entry = from.kind === 'agent' || from.kind === 'agent-tool' ? from.entry?.move('suspend_person_agent_view') : undefined;
      route = { kind, from: from.kind === 'prior-application-history' || from.kind === 'goal-material-history' || from.kind === 'personal-history-reply' ? from.from : from, focus: from.kind === 'goal-material-history' ? 'open-material-history' : focus, entry, direct: kind === 'connections' };
      render('settings-heading');
    }, opener, undefined, true);
  }

  function leaveSettings() {
    if (!isSettingsRoute(route)) return;
    const { from, focus, entry } = route;
    const fromWorkspaceSettings = from.kind === 'agent' && !route.direct && focus === 'nav-settings';
    if (from.kind === 'agent' || from.kind === 'agent-tool') {
      const session = entry?.move('enter_person_agent');
      if (from.kind === 'agent-tool') from.documentPacket = false;
      from.entry = from.kind === 'agent' ? session : agentToolEntry(session, from.tool);
    }
    epoch++;
    route = from;
    if (fromWorkspaceSettings) delete from.view.returnFocus;
    else if (from.kind === 'agent') from.view.returnFocus = focus === 'verified-openings' || focus === 'verified-opening-history' ? focus : 'connections';
    if (from.kind === 'detail' && (from.state === 'loading' || from.entry || focus === 'verified-openings' || focus === 'verified-opening-history')) {
      void openGoal(from.id, from.origin, focus ?? 'nav-settings', from.expandedSources, { restoreHistoryAccess: from.restoreHistoryAccess });
      return;
    }
    if (from.kind === 'editor' && draft?.saved) render('open-saved', { top: 0 });
    else render(focus ?? 'nav-settings');
    if (fromWorkspaceSettings && route === from) restoreFocus('nav-settings');
    if (from.kind === 'today') void loadToday();
  }

  function leaveConnections() {
    if (route.kind !== 'connections') return;
    if (route.direct) { leaveSettings(); return; }
    route = { ...route, kind: 'settings' };
    render('open-connections');
  }

  function openCareerProfile(current: () => boolean, destination: WritingProfileDestination,
    holdPreparation?: () => ((restoreFocus: boolean) => void) | null) {
    leaveCurrentGoal(() => {
      if (disposed || !current()) return;
      if (writingInvoke) {
        const from = route;
        const position = captureDocumentScroll(doc);
        const opener = doc.activeElement instanceof HTMLElement && content.contains(doc.activeElement) ? doc.activeElement : null;
        const returnPreparation = holdPreparation?.();
        if (destination === 'writing-letter' && !returnPreparation) return;
        const panel = doc.createElement('main'); panel.className = content.className; panel.id = 'main-content';
        writingProfileReturn = { from, destination, panel, position, opener, returnPreparation: returnPreparation ?? undefined };
        // Keep the original preparation connected for any request already in
        // flight, but remove it from navigation and accessibility until Back.
        content.hidden = true; content.setAttribute('inert', ''); content.removeAttribute('id');
        content.after(panel);
        const selection = doc.getSelection();
        if (selection?.anchorNode && selection.focusNode && content.contains(selection.anchorNode) && content.contains(selection.focusNode)) {
          selection.removeAllRanges();
        }
        epoch++; refreshAfterToday = false;
        route = { kind: 'profile' };
        updateNavigation();
        publishStatus('');
        profileMounted = true;
        profile.mount(panel);
        return;
      }
      epoch++; refreshAfterToday = false;
      route = { kind: 'profile' };
      render();
    });
  }

  function closeWritingProfile() {
    const held = writingProfileReturn;
    if (!held) return;
    writingProfileReturn = undefined;
    profile.unmount(); profileMounted = false;
    held.panel.remove();
    content.id = 'main-content'; content.hidden = false; content.removeAttribute('inert');
    return held;
  }

  function openCvImport(returned: () => void) {
    openOver(returned, panel => {
      careerDocumentsScreen.mount(panel);
      return () => careerDocumentsScreen.unmount();
    });
  }

  function openContactDetails(returned: (said?: string) => void) {
    let said: string | undefined;
    openOver(() => {
      returned(said);
      if (said) { if (writingProfileReturn) publishStatus(said); else announce(said); }
    }, panel => profile.mountContactDetails(panel, words => { said = words; returnFromCvImport(); }));
  }

  function openOver(returned: () => void, mount: (panel: HTMLElement) => () => void) {
    if (disposed || cvImport) return;
    cancelGoalDeparture();
    const page = writingProfileReturn?.panel ?? content;
    const panel = doc.createElement('main'); panel.className = content.className; panel.id = 'main-content';
    const position = captureDocumentScroll(doc);
    page.hidden = true; page.setAttribute('inert', ''); page.removeAttribute('id');
    page.after(panel);
    cvImport = { route, page, panel, returned, position, leave: mount(panel) };
  }

  function closeCvImport() {
    const held = cvImport;
    if (!held) return;
    cvImport = undefined;
    held.leave();
    held.panel.remove();
    held.page.id = 'main-content'; held.page.hidden = false; held.page.removeAttribute('inert');
    return held;
  }

  function returnFromCvImport() {
    const held = closeCvImport();
    held?.position.restore();
    held?.returned();
  }

  /** Open the place where an applicant is confirmed, keeping the goal and page to come back to. */
  function openApplicantSetup() {
    const verified = (history: boolean) => history
      ? { focus: 'verified-opening-history', page: 'requirements and evidence' }
      : { focus: 'verified-openings', page: 'previously verified openings' };
    let back: NonNullable<typeof profileGoalReturn>;
    if (route.kind === 'followed-companies') back = { from: route.from, focus: 'open-followed-companies', page: 'followed companies' };
    else if (route.kind === 'verified-openings') back = { from: route.from, ...verified(route.history) };
    else if (route.kind === 'prior-application-history') back = { from: route.from, focus: 'campaign-shortlist-heading',
      page: 'application history', posting: route.posting };
    else if (route.kind === 'agent-tool') back = { from: route.from.from, ...verified(route.tool.kind === 'verified-opening-history') };
    else return;
    leaveCurrentGoal(() => {
      epoch++; refreshAfterToday = false;
      profileGoalReturn = back;
      route = { kind: 'profile' };
      render();
      profile.openApplicantSetup();
    });
  }

  /** Reopen the saved goal, then the page which asked for applicant setup. */
  async function reopenChosenPage() {
    if (!profileGoalReturn) return;
    const { from, focus, posting } = profileGoalReturn;
    profileGoalReturn = undefined;
    const opening = openGoal(from.id, from.origin, focus, from.expandedSources);
    const owner = epoch;
    await opening;
    if (disposed || epoch !== owner || route.kind !== 'detail' || route.state !== 'ready') return;
    if (!posting) { content.querySelector<HTMLButtonElement>(`[data-action="${focus}"]`)?.click(); return; }
    const child = route.entry?.openApplicationHistory(posting);
    route = priorHistoryRoute(rememberOpenSources(route), posting, child);
    render();
  }

  /** Verified openings and History explain their own state, so add only the missing profile. */
  function offerApplicantSetup(page: Route) {
    if (!readApplicantProfile || profileNotice?.route === page) return;
    const node: HTMLElement = doc.createElement('div');
    const held = profileNotice = { route: page, node };
    void applicantProfileProblem(readApplicantProfile).then(problem => {
      if (!problem || disposed || route !== page || profileNotice !== held) return;
      held.node = applicantProfileNotice(doc, problem, openApplicantSetup);
      content.append(held.node);
    });
  }

  /** Above an unfinished letter preparation there is no way there which keeps it. */
  function writingPreferencesFromProfile() {
    if (!writingPreferences) return undefined;
    if (!writingProfileReturn) return () => openSettings('writing-preferences');
    if (writingProfileReturn.destination !== 'writing-settings') return undefined;
    return () => {
      returnFromCareerProfile();
      if (route.kind === 'settings') { route = { ...route, kind: 'writing-preferences' }; render(); }
    };
  }

  function returnFromCareerProfile() {
    if (!writingProfileReturn && profileGoalReturn) {
      const { from, focus } = profileGoalReturn;
      profileGoalReturn = undefined;
      void openGoal(from.id, from.origin, focus, from.expandedSources);
      return;
    }
    if (!writingProfileReturn) { goToday('profile'); return; }
    const active = doc.activeElement;
    const ownsFocus = !doc.hidden && doc.hasFocus() && writingProfileReturn.panel.contains(active);
    const laterPosition = captureDocumentScroll(doc);
    const held = closeWritingProfile()!;
    route = held.from;
    epoch++;
    updateNavigation();
    if (held.returnPreparation) {
      held.returnPreparation(ownsFocus);
      if (!ownsFocus) laterPosition.restore();
    } else if (ownsFocus && held.opener?.isConnected) {
      held.position.restore();
      focusWithoutMovingReadingPosition(held.opener);
      revealWorkspaceControl(held.opener);
    } else laterPosition.restore();
  }

  function goToday(origin: 'editor' | 'detail' | 'profile' | 'goal-draft' | 'nav', opener?: HTMLButtonElement) {
    leaveCurrentGoal(() => showToday(origin), opener, undefined, true);
  }

  function showToday(origin: 'editor' | 'detail' | 'profile' | 'goal-draft' | 'nav' | 'directions' | 'inbox' | 'listings' | 'applications' | 'campaign-activity') {
    const previous = route;
    epoch++;
    refreshAfterToday = false;
    const saved = draft?.saved;
    if (saved) draft = null;
    route = { kind: 'today' };
    if (mountedSearchGoal) announce('');
    let detailFocus = previous.kind === 'detail' && previous.origin !== 'recent' && confirmed && recent?.id !== confirmed.id
      ? 'open-confirmed' : 'open-recent';
    if (previous.kind === 'detail' && previous.origin === 'earlier') {
      detailFocus = earlier.goals.some(({ id }) => id === previous.id && isEarlierGoal(id, recent, confirmed))
        ? earlierGoalFocus(previous.id) : 'toggle-earlier-goals';
    }
    const destinations = {
      detail: detailFocus, directions: 'compare-directions', inbox: 'browser-inbox',
      listings: 'listings', applications: 'applications', 'campaign-activity': 'campaign-activity', 'goal-draft': 'open-goal-draft', profile: 'open-profile',
      editor: draft ? 'resume' : saved ? (recent?.id === saved.id ? 'open-recent' : 'open-confirmed') : 'create',
      nav: draft ? 'resume' : null,
    };
    const activityTop = origin === 'campaign-activity' && previous.kind === 'campaign-activity' ? previous.todayTop : undefined;
    render(destinations[origin], { top: activityTop ?? (origin === 'detail' ? todayPosition : 0), preserve: activityTop !== undefined });
    if (activityTop !== undefined) (doc.scrollingElement ?? doc.documentElement).scrollTop = activityTop;
    void loadToday();
  }

  function enterEditor(resume: boolean) {
    if (!mayLeavePrivateExperience()) return;
    if (!resume) {
      if (draft) return;
      draft = { title: '', aim: '', id: null, attempt: null, uncertain: false, conflict: false, saving: false, saved: null, message: '', error: null, discardPrompt: false };
    }
    if (!draft) return;
    epoch++;
    refreshAfterToday = false;
    route = { kind: 'editor' };
    render(draft.conflict ? 'back-editor' : draft.uncertain ? 'save' : 'title', { top: 0 });
  }

  async function openGoal(id: string, origin: DetailOrigin, returnFocus?: string, expandedSources?: string[],
    { restoreHistoryAccess = false, resume, linked }: {
      restoreHistoryAccess?: boolean;
      resume?: CapturedAttachments;
      linked?: { goal: Goal; listing: BrowserListing };
    } = {}) {
    if (!mayLeavePrivateExperience()) return;
    epoch++;
    const owner = epoch;
    refreshAfterToday = false;
    if (route.kind === 'today') todayPosition = doc.scrollingElement?.scrollTop ?? 0;
    if (route.kind === 'editor' || route.kind === 'goal-draft') todayPosition = 0;
    const native = restoreHistoryAccess || options.retainedInvoke || !options.adapter
      ? openPersonGoal(id, options.retainedInvoke, restoreHistoryAccess) : undefined;
    route = { kind: 'detail', id, origin, state: 'loading', entry: native?.entry, expandedSources, restoreHistoryAccess };
    render('detail-heading', { top: 0 });
    const linkedRead = linked && followLinkedPreparation(content);
    const stillReadingHere = reading.capture();
    const openingFocus = focusVersion;
    let result;
    try { result = native ? { ok: true as const, value: await native.goal } : await adapter.get(id); }
    catch (error) { result = { ok: false as const, code: error && typeof error === 'object' && 'code' in error && error.code === 'goal_not_found'
      ? 'goal_not_found' as const : 'store_unavailable' as const }; }
    const continueToLinked = linkedRead?.current();
    linkedRead?.stop();
    if (disposed || epoch !== owner || route.kind !== 'detail' || route.id !== id) return;
    const opened = result.ok && result.value.id === id;
    if (result.ok && opened) route = { kind: 'detail', id, origin, state: 'ready', goal: result.value, expandedSources, entry: native?.entry };
    else route = {
      kind: 'detail', id, origin, returnFocus, expandedSources, restoreHistoryAccess,
      state: !result.ok && result.code === 'goal_not_found' ? 'missing' : 'unavailable',
    };
    const active = doc.activeElement as HTMLElement | null;
    const shouldFocusRetry = !opened && active?.dataset.focus === 'detail-heading';
    const returnedFocus = opened && active?.dataset.focus === 'detail-heading' && focusVersion === openingFocus
      ? returnFocus : undefined;
    const stillHere = stillReadingHere();
    render(shouldFocusRetry ? 'retry-detail' : returnedFocus ?? null, {
      preserve: !stillHere,
      fallback: returnedFocus ? 'detail-heading' : undefined,
    });
    if (stillHere && returnedFocus === 'browser-documents') {
      if (resume) goalListings?.resume(resume);
      else if (linked && continueToLinked && result.ok) {
        if (result.value.createdAt === linked.goal.createdAt && result.value.title === linked.goal.title)
          goalListings?.prepareLinked(linked.listing);
        else announce('Kareero could not confirm the linked listing and its goal.');
      }
    }
    if (!opened) announce(!result.ok && result.code === 'goal_not_found' ? 'This goal could not be found.'
      : restoreHistoryAccess ? 'Can’t restore application history for this goal right now.' : 'Can’t open this goal right now.');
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
        announce(checked.message, current.error);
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
    const stillReadingHere = reading.capture();
    const readPendingFields = watchPendingGoalFields(content);
    let result;
    try { result = await adapter.create(input); } catch { result = { ok: false as const, code: 'save_outcome_unknown' as const }; }
    if (disposed || draft !== current) return;
    current.saving = false;
    const inEditor = route.kind === 'editor';
    const active = doc.activeElement as HTMLElement | null;
    const stillOnAction = inEditor && (initiatingKey === 'save' || initiatingKey === 'title' || initiatingKey === 'aim')
      && active?.dataset.focus === initiatingKey && focusVersion === initiatingVersion;
    const restoreFieldReading = inEditor ? readPendingFields() : undefined;
    const ownsFocus = stillOnAction && !restoreFieldReading && stillReadingHere();
    // A later Tab back to the replacing button needs a destination, without the original scroll request.
    const replaceSave = inEditor && active?.dataset.focus === 'save';
    const canRender = inEditor || route.kind === 'today';
    if (result.ok) {
      const resumeOwnedFocus = route.kind === 'today' && active?.dataset.focus === 'resume';
      current.saved = result.value;
      current.uncertain = false;
      current.message = 'Goal saved on this device';
      confirmed = result.value;
      notice = current.message;
      const editorInSettings = isSettingsRoute(route) && route.from.kind === 'editor';
      if (!inEditor && !editorInSettings) draft = null;
      if (canRender) {
        const next = resumeOwnedFocus ? (recent?.id === confirmed.id ? 'open-recent' : 'open-confirmed') : null;
        render(ownsFocus || replaceSave ? 'open-saved' : next, ownsFocus ? { top: 0 } : { preserve: true });
        stopCaretCorrection = restoreFieldReading?.();
      }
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
      current.message = 'We can’t confirm whether this goal was saved. Check and try again will send the same request to this device.';
    } else if (result.code === 'validation' && result.field !== 'id') {
      const messages: Record<Exclude<Field, 'id'>, string> = { title: 'Check the goal title and try again.', aim: 'Check the aim and try again.' };
      current.error = { field: result.field, message: messages[result.field] };
      current.message = '';
      if (canRender) render(ownsFocus ? result.field : null, { preserve: !ownsFocus });
      stopCaretCorrection = restoreFieldReading?.();
      announce(current.error.message, current.error); return;
    } else if (result.code === 'validation') {
      current.conflict = true;
      current.message = 'This goal could not be prepared. Your entries are still here. Return or discard this draft before starting another.';
    } else {
      current.message = 'Couldn’t save this goal. Your entries are still here.';
    }
    if (canRender) render(ownsFocus || replaceSave ? (current.conflict ? 'back-editor' : 'save') : null, { preserve: !ownsFocus });
    stopCaretCorrection = restoreFieldReading?.();
    announce(current.message);
  }

  // A native button activates on keydown. Its repeats can reach a new submit control before keyup.
  function enterKey(event: KeyboardEvent) {
    return event.code || (event.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD ? 'NumpadEnter' : 'Enter');
  }
  function releaseOpeningKey() { openingKey = null; }
  function onEditorKeyDown(event: KeyboardEvent) {
    if (event.key !== 'Enter' || event.defaultPrevented || event.isComposing) return;
    const key = enterKey(event);
    if (route.kind === 'today' && event.target instanceof HTMLButtonElement &&
        event.target.matches('[data-action="create"], [data-action="resume"]')) {
      openingKey = key;
    } else if (openingKey === key) {
      if (!event.repeat) releaseOpeningKey();
      else if (route.kind === 'editor') event.preventDefault();
    }
  }
  function onEditorKeyUp(event: KeyboardEvent) {
    if (event.key === 'Enter' && enterKey(event) === openingKey) releaseOpeningKey();
  }

  function onInput(event: Event) {
    if (!draft || route.kind !== 'editor' || draft.saving || draft.uncertain || draft.saved || draft.conflict) return;
    const target = event.target;
    if (!(target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)) return;
    const field = target.id === 'goal-title' ? 'title' : target.id === 'goal-aim' ? 'aim' : null;
    if (!field || draft[field] === target.value) return;
    draft[field] = target.value;
    const previous = draft.error;
    if (previous?.field !== field) return;
    // Keep an unrelated problem and the current editing range intact while typing.
    const checked = validateGoalField(field, target.value);
    if (!checked.ok && checked.message === previous.message) return;
    draft.error = checked.ok ? null : { field, message: checked.message };
    updateGoalFieldError(target, draft.error?.message ?? '');
    if (announcedProblem === previous && live.textContent === previous.message) announce('');
  }
  function onSubmit(event: Event) {
    if (event.target instanceof HTMLFormElement && event.target.id === 'goal-form') { event.preventDefault(); void saveDraft(); }
  }
  function onClick(event: Event) {
    const target = event.target instanceof Element ? event.target.closest<HTMLButtonElement>('button[data-action]') : null;
    if (!target || !root.contains(target) || target.closest('[hidden], [inert]')) return;
    // These exits leave from the page under the import, so its own questions can be seen.
    if (target.dataset.action === 'today' || target.dataset.action === 'settings') closeCvImport();
    switch (target.dataset.action) {
      case 'verified-opening-history':
      case 'verified-openings': {
        const from = route;
        if (from.kind !== 'detail' || from.state !== 'ready' || !from.goal) break;
        const goal = from.goal;
        const history = target.dataset.action === 'verified-opening-history';
        if (history && !options.verifiedOpenings && !from.entry) break;
        leaveCurrentGoal(() => {
          epoch++;
          route = { kind: 'verified-openings', from: rememberOpenSources(from), goal,
            child: from.entry?.openFeature('verified_openings'), history };
          render();
        }, target);
        break;
      }
      case 'open-agent': openAgent(target); break;
      case 'open-saved-search': openAgent(target, true); break;
      case 'open-followed-companies': openFollowedCompanies(target); break;
      case 'back-from-followed-companies': returnFromFollowedCompanies(); break;
      case 'open-material-history':
        if (route.kind === 'detail' && route.state === 'ready') {
          const from = route;
          leaveCurrentGoal(() => {
            route = { kind: 'goal-material-history', from: rememberOpenSources(from), entry: from.entry?.moveMaterials('open_history') };
            render();
          }, target);
        }
        break;
      case 'settings': openSettings('settings', target); break;
      case 'open-connections':
        if (route.kind === 'settings') { route = { ...route, kind: 'connections' }; render('settings-heading'); }
        break;
      case 'open-portal-passwords':
        if (route.kind === 'settings') { route = { ...route, kind: 'portal-passwords' }; render(); }
        break;
      case 'open-career-documents':
        if (route.kind === 'settings') { route = { ...route, kind: 'career-documents' }; render(); }
        break;
      case 'open-writing-preferences':
        if (route.kind === 'settings' && writingPreferences) { route = { ...route, kind: 'writing-preferences' }; render(); }
        break;
      case 'open-browser-companion':
        if (route.kind === 'settings') { route = { ...route, kind: 'browser-companion' }; render(); }
        break;
      case 'open-vacancy-sources':
        if (route.kind === 'settings') { route = { ...route, kind: 'vacancy-sources' }; render(); }
        break;
      case 'back-settings': leaveSettings(); break;
      case 'browser-inbox': openInbox(target); break;
      case 'listings': openListingRoute('listings', target); break;
      case 'applications':
        if (route.kind === 'today') { epoch++; refreshAfterToday = false; route = {kind: 'applications'}; render(); }
        break;
      case 'campaign-activity':
        if (route.kind === 'today') {
          epoch++;
          refreshAfterToday = false;
          route = { kind: 'campaign-activity', todayTop: (doc.scrollingElement ?? doc.documentElement).scrollTop };
          render();
        }
        break;
      case 'compare-directions':
        if (mayLeavePrivateExperience()) { epoch++; refreshAfterToday = false; route = {kind: 'directions'}; render(); }
        break;
      case 'today': if (route.kind !== 'today') goToday('nav', target); break;
      case 'open-profile':
        if (mayLeavePrivateExperience()) { epoch++; refreshAfterToday = false; route = { kind: 'profile' }; render(); }
        break;
      case 'create': enterEditor(false); break;
      case 'resume': enterEditor(true); break;
      case 'back-editor': goToday('editor', target); break;
      case 'back-detail': goToday('detail', target); break;
      case 'retry-today': if (todayRead !== 'loading') void loadToday(); break;
      case 'open-goal-draft':
        if (mayLeavePrivateExperience()) { epoch++; route = { kind: 'goal-draft' }; render(); }
        break;
      case 'open-recent': if (recent) void openGoal(recent.id, 'recent'); break;
      case 'open-confirmed': if (confirmed) void openGoal(confirmed.id, 'confirmed'); break;
      case 'open-saved': if (draft?.saved) void openGoal(draft.saved.id, 'saved'); break;
      case 'toggle-earlier-goals':
        if (earlier.state === 'closed') void loadEarlierGoals();
        else {
          earlierSequence++;
          earlier = { state: 'closed', goals: [], nextGoalId: null };
          if (live.textContent === 'Checking earlier goals…') announce('');
          render();
        }
        break;
      case 'load-earlier-goals': if (earlier.nextGoalId) void loadEarlierGoals(earlier.nextGoalId); break;
      case 'retry-earlier-goals': if (earlier.state === 'unavailable') void loadEarlierGoals(earlier.nextGoalId ?? undefined); break;
      case 'open-earlier-goal': {
        const selected = earlier.goals.find(({ id }) => id === target.dataset.goalId && isEarlierGoal(id, recent, confirmed));
        if (route.kind === 'today' && selected) void openGoal(selected.id, 'earlier');
        break;
      }
      case 'retry-detail':
        if (route.kind === 'detail') void openGoal(route.id, route.origin, route.returnFocus, route.expandedSources, { restoreHistoryAccess: route.restoreHistoryAccess });
        break;
      case 'ask-discard': if (draft && !draft.saving) { draft.discardPrompt = true; render('keep-draft'); } break;
      case 'keep-draft': if (draft) { draft.discardPrompt = false; render('ask-discard'); } break;
      case 'confirm-discard': if (draft && !draft.saving) { draft = null; notice = ''; goToday('editor'); } break;
    }
  }
  // The inbox can mount before Return is released.
  // Transfer only the press that belonged to its focused opener.
  function takeOpeningPress(active: Element | null) {
    const press = pendingOpeningPress;
    pendingOpeningPress = undefined;
    return press?.start.target === active ? press : undefined;
  }
  function onInboxExitKeyDown(event: KeyboardEvent) {
    if (event.isComposing) { inboxExitPress = undefined; return; }
    if (event.defaultPrevented) return;
    const target = event.target;
    if (returnedInboxPress) {
      const press = returnedInboxPress;
      if (route.kind !== 'today' || target !== press.control || target !== doc.activeElement || !press.control.isConnected) {
        returnedInboxPress = undefined;
      } else if (isListingEnterModifier(event)) press.modifierChanged = true;
      else if (event.key === 'Enter' && listingEnterKey(event) === press.key) {
        if (event.repeat || press.modifierChanged) { event.preventDefault(); return; }
        returnedInboxPress = undefined;
      }
    }
    if (route.kind !== 'inbox' || route.from) return;
    if (isListingEnterModifier(event)) {
      if (inboxExitPress && target === inboxExitPress.start.target) inboxExitPress.modifierChanged = true;
    } else if (event.key === 'Enter' && !event.repeat && target instanceof HTMLButtonElement && target === doc.activeElement
      && target.hasAttribute('data-inbox-exit') && content.contains(target)
      && !target.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled')) {
      inboxExitPress = { start: event, modifierChanged: false };
    } else if (event.key !== 'Enter') inboxExitPress = undefined;
  }
  const goalDepartureControls = '[data-action="open-agent"], [data-action="open-saved-search"], [data-action="open-material-history"], ' +
    '[data-agent-departure], [data-action="today"], [data-action="settings"]';
  function departureKey(event: KeyboardEvent) {
    return event.key === ' ' ? 'Space' : listingEnterKey(event);
  }
  function isGoalDepartureChoice(target: HTMLButtonElement) {
    return !!goalDeparture && (target.hasAttribute('data-packet-departure') ||
      [...wordingDepartures].some(owner => owner.ownsChoice(target, goalDeparture!.lifetime.signal)));
  }
  function canStartGoalDeparture() {
    return wordingDepartures.size > 0 ||
      route.kind === 'agent' || route.kind === 'agent-tool' || (route.kind === 'detail' && route.state === 'ready');
  }
  function trackGoalDepartureKey(event: KeyboardEvent, target: EventTarget | null) {
    if ((event.key !== 'Enter' && event.key !== ' ') ||
      !(target instanceof HTMLElement) || target !== doc.activeElement) return;
    const key = departureKey(event);
    const held = goalDepartureKeys.get(key);
    const choice = target instanceof HTMLButtonElement && isGoalDepartureChoice(target);
    const opener = target === goalDeparture?.opener || target.matches(goalDepartureControls);
    const wording = target.hasAttribute('data-personal-wording-decision');
    // WebKit can reset repeat after a modifier edge. Wording controls can
    // receive a held key from any focused control, even without a departure.
    if (held && !held.start.defaultPrevented) {
      if (wording || (held.departure && (choice || opener))) event.preventDefault();
      if (wording || held.departure) return;
    }
    if (canStartGoalDeparture() &&
      !event.repeat && !target.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled'))
      goalDepartureKeys.set(key, { start: event, departure: choice });
  }
  const replyNavigationKeys = new Map<string, { opener: HTMLButtonElement; blocked: boolean }>();
  const replyNavigationKey = (event: KeyboardEvent) => event.key === 'Enter' ? listingEnterKey(event)
    : event.key === ' ' || event.key === 'Spacebar' ? 'Space' : null;
  function onReplyNavigationKeyDown(event: KeyboardEvent) {
    const key = replyNavigationKey(event);
    const target = event.target;
    if (!key || event.isComposing || !(target instanceof HTMLElement)) return;
    const previous = replyNavigationKeys.get(key);
    if (previous) { event.preventDefault(); return; }
    if (!(target instanceof HTMLButtonElement) || !target.hasAttribute('data-reply-history-navigation')) return;
    const blocked = event.repeat || !!target.closest('[hidden], [inert], [aria-disabled="true"], :disabled');
    replyNavigationKeys.set(key, { opener: target, blocked });
    if (blocked) event.preventDefault();
  }
  function onOpeningKeyDown(event: KeyboardEvent) {
    onReplyNavigationKeyDown(event);
    if (event.defaultPrevented) return;
    if (event.target instanceof HTMLElement && event.target.closest('[hidden], [inert]')) return;
    if (event.key === 'Enter' && event.repeat && event.target instanceof HTMLButtonElement &&
      event.target.matches('[data-action="open-writing-preferences"]')) { event.preventDefault(); return; }
    onInboxExitKeyDown(event);
    onEditorKeyDown(event);
    if (!event.defaultPrevented && !event.repeat && event.target instanceof HTMLButtonElement &&
      event.target.matches('[data-action="verified-openings"], [data-agent-focus="verified-openings"]')) {
      verifiedEntryKey = verifiedOpeningActivationKey(event);
    }
    if (event.defaultPrevented || event.isComposing) return;
    if (event.target instanceof HTMLButtonElement && event.target.matches('[data-action="open-followed-companies"], [data-review-followed-companies]')) {
      const key = verifiedOpeningActivationKey(event);
      if (key && event.repeat) { event.preventDefault(); return; }
      if (key) companyEntryKey = key;
    }
    if (route.kind === 'followed-companies' && route.searchTerms !== undefined && event.target instanceof HTMLButtonElement
      && event.target.matches('[data-action="back-from-followed-companies"]')) {
      const key = verifiedOpeningActivationKey(event);
      if (key && event.repeat) { event.preventDefault(); return; }
      if (key) verifiedEntryKey = key;
    }
    if (route.kind === 'agent-tool' && route.tool.kind === 'verified-opening-history') {
      const earlier = route.historyBackPress;
      if (earlier && isListingEnterModifier(event)) earlier.modifierChanged = true;
      if (event.key === 'Enter' && !event.repeat && event.target === route.historyBack && doc.activeElement === route.historyBack
        && (!earlier || listingEnterKey(event) !== listingEnterKey(earlier.start) || !earlier.modifierChanged)) {
        route.historyBackPress = { start: event, modifierChanged: false };
      }
    }
    if (pendingOpeningPress && isListingEnterModifier(event)) pendingOpeningPress.modifierChanged = true;
    const target = event.target;
    if (canStartGoalDeparture() && event.repeat && (event.key === 'Enter' || event.key === ' ') &&
        target instanceof HTMLButtonElement &&
        (target.matches(goalDepartureControls) || target.hasAttribute('data-personal-wording-decision'))) {
      event.preventDefault();
      return;
    }
    trackGoalDepartureKey(event, target);
    if (event.defaultPrevented || event.key !== 'Enter' || event.repeat) return;
    pendingOpeningPress = target instanceof HTMLButtonElement && target === doc.activeElement && !target.disabled &&
      target.matches('[data-action="open-saved-search"], [data-action="browser-inbox"], [data-focus="review-inbox"], [data-agent-focus="source-inbox"]')
      ? { start: event, modifierChanged: false } : undefined;
  }
  function onOpeningKeyUp(event: KeyboardEvent) {
    const key = replyNavigationKey(event);
    const press = key && replyNavigationKeys.get(key);
    if (key) replyNavigationKeys.delete(key);
    if (press && (press.blocked || event.target !== press.opener)) event.preventDefault();
    onEditorKeyUp(event);
    if (verifiedEntryKey === verifiedOpeningActivationKey(event)) verifiedEntryKey = undefined;
    if (companyEntryKey === verifiedOpeningActivationKey(event)) companyEntryKey = undefined;
    if (event.key === 'Enter') {
      if (inboxExitPress && listingEnterKey(event) === listingEnterKey(inboxExitPress.start)) inboxExitPress = undefined;
      if (returnedInboxPress && listingEnterKey(event) === returnedInboxPress.key) returnedInboxPress = undefined;
    } else if (!event.isComposing && isListingEnterModifier(event)) {
      if (inboxExitPress && event.target === inboxExitPress.start.target) inboxExitPress.modifierChanged = true;
      if (returnedInboxPress && event.target === returnedInboxPress.control) returnedInboxPress.modifierChanged = true;
    }
    if (route.kind === 'agent-tool' && route.historyBackPress) {
      if (event.key === 'Enter' && listingEnterKey(event) === listingEnterKey(route.historyBackPress.start)) route.historyBackPress = undefined;
      else if (isListingEnterModifier(event)) route.historyBackPress.modifierChanged = true;
    }
    if (event.key === 'Enter' || event.key === ' ') {
      const key = departureKey(event);
      const press = goalDepartureKeys.get(key);
      goalDepartureKeys.delete(key);
      if (event.key === ' ' && press && event.target instanceof HTMLButtonElement && event.target !== press.start.target &&
          ((press.departure && (isGoalDepartureChoice(event.target) || event.target.matches(goalDepartureControls))) ||
            (!press.start.defaultPrevented && event.target.hasAttribute('data-personal-wording-decision')))) {
        event.preventDefault();
      }
    }
    if (!pendingOpeningPress) return;
    if (event.key === 'Enter' && listingEnterKey(event) === listingEnterKey(pendingOpeningPress.start)) pendingOpeningPress = undefined;
    else if (isListingEnterModifier(event)) pendingOpeningPress.modifierChanged = true;
  }
  function releaseInboxExit() { inboxExitPress = undefined; returnedInboxPress = undefined; }
  function onInboxExitFocusOut(event: FocusEvent) {
    if (event.target === inboxExitPress?.start.target) inboxExitPress = undefined;
    if (event.target === returnedInboxPress?.control) returnedInboxPress = undefined;
  }
  function releaseOpeningKeys() {
    replyNavigationKeys.clear();
    releaseOpeningKey();
    verifiedEntryKey = undefined;
    companyEntryKey = undefined;
    pendingOpeningPress = undefined;
    releaseInboxExit();
    goalDepartureKeys.clear();
    cancelGoalDeparture();
    if (route.kind === 'agent-tool') route.historyBackPress = undefined;
  }
  function onOpeningVisibility() {
    if (!doc.hidden) return;
    companyEntryKey = undefined;
    replyNavigationKeys.clear();
    releaseInboxExit();
    pendingOpeningPress = undefined;
    goalDepartureKeys.clear();
    cancelGoalDeparture();
    if (route.kind === 'agent-tool') route.historyBackPress = undefined;
  }
  root.addEventListener('keydown', onOpeningKeyDown, true);
  doc.addEventListener('keyup', onOpeningKeyUp, true);
  doc.addEventListener('visibilitychange', onOpeningVisibility, true);
  doc.addEventListener('pointerdown', releaseInboxExit, true);
  doc.addEventListener('focusout', onInboxExitFocusOut, true);
  doc.defaultView?.addEventListener('blur', releaseOpeningKeys);
  root.addEventListener('input', onInput);
  root.addEventListener('submit', onSubmit);
  root.addEventListener('click', onClick);
  function onFocusIn(event: FocusEvent) {
    const target = event.target;
    const campaignControl = target instanceof HTMLElement &&
      target.matches(':is(.campaign-activity, .campaign-activity-settings) :is(button, summary)');
    const tracked = target instanceof HTMLElement && root.contains(target) &&
      (campaignControl || target.closest('.today-summary, .today-destinations, .goal-editor, .app-header, [data-action="back-detail"], ' +
        '.goal-heading, .goal-actions, .goal-task, .saved-group > button, .saved-rows > .button, .saved-actions, ' +
        '.saved-pagination, .manual-shelf .vacancy-search, .captured-packet, .application-fact-visit, .vacancy-saved-row, .goal-shortlist > .campaign-shortlist, ' +
        '.panta-start, .vacancy-search .panta-fields, .vacancy-search .panta-review, .listing-workspace, ' +
        '.agent-heading, .agent-saved, .campaign-publication-row, .followed-companies'));
    const preserve = target instanceof HTMLElement && restoringReadingPosition(target);
    // A shortlist retry lands at the heading once. It must not scroll back there after publication.
    const temporaryHeading = tracked && target.matches('.campaign-shortlist > h2');
    const pressed = goalPress.active(target);
    reading.trackFocus(tracked && !preserve && !temporaryHeading && !pressed ? target : null);
    if (restoringFocus || preserve) return;
    const version = ++focusVersion;
    if (!tracked || pressed || companyArrival?.pointerActive(target)) return;
    // The captured editor reveals these with their labels and cancels late Tab movement on user input.
    if (target.closest('.captured-packet') && target.matches(
      '.packet-question > input, .packet-question > textarea, [data-packet-review-control], ' +
      '[data-packet-review-save], [data-packet-decision], .packet-document-heading')) return;
    queueMicrotask(() => {
      if (disposed || version !== focusVersion || doc.activeElement !== target || companyArrival?.pointerActive(target)) return;
      if (campaignControl && !doc.hasFocus()) return;
      // The campaign controls need only the three pixel outline and its three pixel offset.
      revealWorkspaceControl(target, target.closest<HTMLElement>('[data-focus-context]'), undefined, campaignControl ? 6 : undefined);
      reading.revealed();
    });
  }
  doc.addEventListener('focusin', onFocusIn, true);
  render();
  void loadToday();
  return { async listRetainedCollections() {
    if (disposed) return null;
    if (route.kind === 'detail') return vacancies?.listRetainedCollections() ?? null;
    if (route.kind === 'agent-tool' && route.tool.kind === 'panta') return agentTool?.listRetainedCollections?.() ?? null;
    return null;
  }, dispose() {
    currentPantaForms.dispose();
    unconfirmedAssessments.clear();
    schedule?.dispose();
    disposed = true;
    releaseInspectionNavigation?.();
    closeCvImport();
    closeWritingProfile();
    cancelGoalDeparture();
    mountedEntry?.close();
    priorHistory?.dispose();
    mountedVerifiedChild?.close();
    mountedFollowedCompanies?.close();
    companyArrival?.dispose();
    companyWorkspace?.dispose();
    exclusionsWorkspace?.dispose();
    epoch++;
    todaySequence++;
    vacancies?.dispose();
    campaignShortlist?.dispose();
    goalListings?.dispose();
    goalManualListings?.dispose();
    inbox?.dispose();
    manualListings?.dispose();
    applications?.dispose();
    campaignActivity?.dispose();
    agentSession?.dispose();
    historyReply?.dispose();
    materialHistory?.dispose();
    verifiedOpenings?.dispose();
    agentTool?.dispose();
    companionSettings?.dispose();
    vacancySourceTrial?.dispose();
    connectionScreen.dispose();
    portalScreen.dispose();
    careerDocumentsScreen.dispose();
    writingPreferencesView?.dispose(); writingPreferencesView = null;
    directions.unmount();
    search.dispose();
    profile.dispose();
    draftReview?.dispose();
    stopEntrance();
    goalPress.dispose();
    reading.dispose();
    doc.removeEventListener('focusin', onFocusIn, true);
    stopCaretCorrection?.();
    releaseOpeningKeys();
    root.removeEventListener('keydown', onOpeningKeyDown, true);
    doc.removeEventListener('keyup', onOpeningKeyUp, true);
    doc.removeEventListener('visibilitychange', onOpeningVisibility, true);
    doc.removeEventListener('pointerdown', releaseInboxExit, true);
    doc.removeEventListener('focusout', onInboxExitFocusOut, true);
    doc.defaultView?.removeEventListener('blur', releaseOpeningKeys);
    root.removeEventListener('input', onInput);
    root.removeEventListener('submit', onSubmit);
    root.removeEventListener('click', onClick);
    root.replaceChildren();
  } };
}

const root = document.querySelector<HTMLElement>('#app');
if (root) mountApp(root);
