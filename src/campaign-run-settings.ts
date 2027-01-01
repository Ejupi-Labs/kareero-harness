import {
  type CampaignAction, type CampaignSettingsService, type RunSettings,
  type WorkerState, type WorkerReview, type WorkerAction, lostRepliesPauseText, workerRecoveryMessage,
  workerHoldMessage, workerEndMessage, workerTroubleMessages,
} from './local-campaign-run-settings';
import { focusWorkspaceControl, watchReadingPosition } from './workspace-focus';

type CampaignSummary = { campaignId: string; revision: number; used?: number; plan: {
  goalId: string; query: string; expiresAt: number; maxRuns?: number;
} };
type Options = { campaign: CampaignSummary; service: CampaignSettingsService; makeId: () => string; back: () => void; backLabel?: string;
  activityGoal?: { id: string; title: string; createdAt: string };
  reviewUnconfirmed?: (resume: (ownsReturn: boolean) => void) => boolean;
};

export function mountCampaignRunSettings(host: HTMLElement, options: Options) {
  const { campaign, service } = options;
  const scope = { goalId: campaign.plan.goalId, campaignId: campaign.campaignId, revision: campaign.revision };
  const doc = host.ownerDocument;
  const element = <K extends keyof HTMLElementTagNameMap>(tag: K, text = '') => {
    const node = doc.createElement(tag);
    node.textContent = text;
    return node;
  };
  const root = element('section');
  root.className = 'detail agent-session';
  const activityGoal = options.activityGoal;
  const reviewUnconfirmed = activityGoal ? options.reviewUnconfirmed : undefined;
  const position = reviewUnconfirmed ? watchReadingPosition(doc) : undefined;
  let focusVersion = 0;
  let focusTracking: AbortController | undefined;
  if (activityGoal) {
    root.classList.add('campaign-activity-settings');
    focusTracking = new AbortController();
    const settingsEvents = { signal: focusTracking.signal };
    const moved = () => { focusVersion++; };
    doc.addEventListener('focusin', moved, settingsEvents);
    doc.defaultView?.addEventListener('blur', moved, settingsEvents);
    root.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    }, settingsEvents);
  }
  const heading = element('h1', 'Campaign run settings');
  heading.tabIndex = -1;
  const notice = element('p');
  notice.setAttribute('role', 'status');
  const body = element('div');
  let campaignState: RunSettings | null = null;
  let device: WorkerState | null = null;
  let deviceAvailable = false;
  let review: WorkerReview | null = null;
  let confirmRevoke = false;
  let busy = false;
  let active = true;
  let campaignToggle: HTMLButtonElement | undefined;
  let suspended = false, checkingReturn = false;
  let applyAfterSelection: (() => void) | undefined;
  const currentView = () => active && !suspended && (!reviewUnconfirmed || root.isConnected);

  function button(label: string, handler: (control: HTMLButtonElement) => void, exit = false) {
    const control = element('button', label);
    control.type = 'button';
    control.className = 'button button-secondary';
    control.disabled = busy;
    control.addEventListener('click', event => {
      if (currentView() && (!busy || (exit && checkingReturn)) && root.contains(control)
          && !control.hidden && !control.disabled && control.getAttribute('aria-disabled') !== 'true'
          && (control !== unconfirmed || event.detail <= 1)) handler(control);
    });
    return control;
  }
  const refresh = button('Check run settings', reload);
  const back = button(options.backLabel ?? 'Back to search', options.back, true);
  const unconfirmed = button('Review unconfirmed runs', inspectUnconfirmed);
  if (reviewUnconfirmed) {
    doc.addEventListener('selectionchange', () => {
      if (doc.getSelection()?.isCollapsed === false) focusVersion++;
      if (!applyAfterSelection || selectingSettingsFeedback()) return;
      const apply = applyAfterSelection;
      applyAfterSelection = undefined;
      apply();
    }, { signal: focusTracking?.signal });
  }
  const runLimit = campaign.plan.maxRuns === undefined ? '' : ` · ${campaign.plan.maxRuns} maximum runs`;
  let expires = new Date(campaign.plan.expiresAt * 1000).toLocaleString();
  const query = element('p', campaign.plan.query);
  root.append(heading);
  if (activityGoal) {
    const goal = activityGoal;
    const date = new Intl.DateTimeFormat(undefined, { year: 'numeric', month: 'short', day: 'numeric',
      hour: 'numeric', minute: '2-digit', timeZoneName: 'short' });
    expires = date.format(campaign.plan.expiresAt * 1000);
    const identity = element('details');
    identity.className = 'campaign-activity-references';
    identity.append(element('summary', 'Full goal and campaign references'),
      element('p', 'Goal ' + scope.goalId), element('p', 'Campaign ' + scope.campaignId));
    query.className = 'campaign-search-name';
    root.append(element('p', `${goal.title} · Goal saved ${date.format(new Date(goal.createdAt))}`), query, identity);
    body.className = 'campaign-controls';
    back.classList.add('campaign-back');
  } else {
    root.append(query);
  }
  const policy = element('p', `Revision ${scope.revision}${runLimit} · expires ${expires}`);
  if (activityGoal) policy.className = 'campaign-policy';
  root.append(policy, notice, refresh, body, back);
  const entryFocus = doc.activeElement;
  const entryFocusVersion = focusVersion;
  host.replaceChildren(root);
  if (!activityGoal) {
    heading.focus();
  } else if (root.isConnected && !doc.hidden && doc.hasFocus() && doc.activeElement === entryFocus
      && focusVersion === entryFocusVersion && doc.getSelection()?.isCollapsed !== false) {
    focusWorkspaceControl(heading);
  }

  function selectingSettingsFeedback() {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed) return false;
    for (let index = 0; index < selection.rangeCount; index++) {
      const range = selection.getRangeAt(index);
      if (range.intersectsNode(body) || range.intersectsNode(notice)) return true;
    }
    return false;
  }

  function inspectUnconfirmed() {
    if (!reviewUnconfirmed || !campaignState?.unsettled || !currentView() || busy) return;
    if (doc.getSelection()?.isCollapsed === false) return;
    const scroll = doc.scrollingElement;
    const top = scroll?.scrollTop, left = scroll?.scrollLeft;
    suspended = true;
    root.hidden = true;
    const opened = reviewUnconfirmed(ownsReturn => {
      if (!active || !root.isConnected || !suspended) return;
      suspended = false;
      root.hidden = false;
      const restore = ownsReturn && doc.hasFocus() && doc.getSelection()?.isCollapsed !== false;
      if (restore) {
        heading.focus({ preventScroll: true });
        if (scroll && doc.scrollingElement === scroll) {
          if (top !== undefined) scroll.scrollTop = top;
          if (left !== undefined) scroll.scrollLeft = left;
        }
      }
      const version = focusVersion;
      const unmoved = position?.capture();
      const owns = () => restore && doc.hasFocus() && doc.activeElement === heading && focusVersion === version
        && doc.getSelection()?.isCollapsed !== false && unmoved?.() === true;
      void checkAfterRuns(owns);
    });
    if (!opened && active) {
      suspended = false;
      root.hidden = false;
    }
  }

  async function checkAfterRuns(owns: () => boolean) {
    if (!currentView() || busy) return;
    checkingReturn = busy = true;
    refresh.disabled = true;
    back.disabled = false;
    // Keep the earlier reading position and text while no settings action can run.
    for (const control of body.querySelectorAll('button')) control.disabled = true;
    unconfirmed.hidden = true;
    if (!selectingSettingsFeedback()) notice.textContent = 'Checking the original campaign settings…';
    const [local, worker] = await Promise.allSettled([service.read(scope), service.workerStatus()]);
    if (!currentView() || !checkingReturn) return;
    const apply = () => {
      if (!currentView() || !checkingReturn) return;
      const handBack = owns();
      confirmRevoke = false;
      review = null;
      campaignState = local.status === 'fulfilled' ? local.value : null;
      device = worker.status === 'fulfilled' ? worker.value : null;
      deviceAvailable = worker.status === 'fulfilled';
      checkingReturn = busy = false;
      draw();
      notice.textContent = !campaignState
        ? 'The campaign revision has changed or could not be read. Return and refresh to check its current settings.'
        : campaignState.unsettled ? 'Campaign settings checked.' : 'No unconfirmed search remains for this campaign.';
      if (handBack && owns()) focusWorkspaceControl(unconfirmed.isConnected ? unconfirmed : heading);
    };
    if (selectingSettingsFeedback()) {
      // Releasing copied text permits the redraw, but cannot restore an older focus intent.
      focusVersion++;
      applyAfterSelection = apply;
    } else apply();
  }

  async function perform(task: () => Promise<string>, errorText: string, pause?: HTMLButtonElement) {
    if (busy || !currentView()) return;
    const version = focusVersion;
    const owned = pause !== undefined && doc.hasFocus() && doc.activeElement === pause;
    busy = true;
    if (pause) {
      // Retain the focused control while the native write and reread settle.
      for (const control of root.querySelectorAll('button')) {
        if (control !== pause) control.disabled = true;
      }
      pause.setAttribute('aria-disabled', 'true');
    } else {
      draw();
    }
    let completed = false;
    try {
      const message = await task();
      completed = true;
      if (active) notice.textContent = message;
    } catch {
      if (active) notice.textContent = errorText;
    } finally {
      busy = false;
      if (active) {
        const handBack = owned && doc.hasFocus() && doc.activeElement === pause && version === focusVersion;
        draw();
        if (handBack && doc.hasFocus() && doc.activeElement === doc.body && version === focusVersion) {
          const resume = completed && campaignState?.paused && !campaignState.revoked ? campaignToggle : undefined;
          focusWorkspaceControl(resume ?? refresh);
        } else if (!pause && doc.activeElement === doc.body) {
          refresh.focus();
        }
      }
    }
  }

  function reload() {
    void perform(async () => {
      confirmRevoke = false;
      review = null;
      const [local, worker] = await Promise.allSettled([service.read(scope), service.workerStatus()]);
      campaignState = local.status === 'fulfilled' ? local.value : null;
      device = worker.status === 'fulfilled' ? worker.value : null;
      deviceAvailable = worker.status === 'fulfilled';
      return campaignState ? '' : 'The campaign revision has changed or could not be read. Return and refresh to check its current settings.';
    }, 'Run settings could not be read.');
  }
  function change(action: CampaignAction, control?: HTMLButtonElement) {
    const previous = campaignState;
    if (!previous) return;
    void perform(async () => {
      campaignState = null;
      confirmRevoke = false;
      await service.change(scope, previous, action, options.makeId());
      campaignState = await service.read(scope);
      return 'Campaign settings updated.';
    }, 'The campaign change could not be confirmed. Check run settings.',
    activityGoal && action === 'pause' ? control : undefined);
  }
  function workerAction(action: WorkerAction) {
    const previous = device;
    if (!previous) return;
    void perform(async () => {
      device = null;
      deviceAvailable = false;
      review = null;
      device = await service.changeWorker(previous, action);
      deviceAvailable = true;
      return 'Worker status updated.';
    }, 'The worker action could not be confirmed. Check run settings.');
  }
  function reviewStart() {
    const previous = device;
    if (!previous) return;
    void perform(async () => {
      review = await service.reviewWorker(previous, 30);
      return 'Review automatic start for this Windows account.';
    }, 'Automatic start could not be reviewed. Check the installed version and run settings.');
  }
  function enable() {
    const approved = review;
    if (!approved) return;
    void perform(async () => {
      review = null;
      device = null;
      deviceAvailable = false;
      device = await service.enableWorker(approved);
      deviceAvailable = true;
      if (!device.configured || device.intent !== 'enabled') throw new Error('Unconfirmed registration');
      return 'Start at sign-in enabled.';
    }, 'The registration could not be confirmed. Check run settings.');
  }

  function draw() {
    refresh.disabled = busy;
    back.disabled = busy;
    body.replaceChildren();
    campaignToggle = undefined;
    const plan = element('section');
    plan.append(element('h2', 'This campaign'));
    if (campaignState) {
      const current = campaignState;
      plan.append(element('p', current.revoked ? 'Authorization revoked.' : current.paused ? 'Paused.' : 'Authorized.'));
      if (!current.revoked && current.paused && current.pausedAfterLostReplies) {
        plan.append(element('p', lostRepliesPauseText(options.campaign.plan, options.campaign.used)));
      }
      if (current.unsettled) {
        plan.append(element('p', 'An existing search is in progress or its outcome is uncertain.'));
        if (reviewUnconfirmed && !busy) {
          unconfirmed.disabled = false;
          unconfirmed.hidden = false;
          plan.append(element('p', 'Resuming the plan does not settle that search.'), unconfirmed);
        }
      }
      for (const hold of current.holds ?? []) plan.append(element('p', workerHoldMessage(hold)));
      if (!current.revoked) {
        campaignToggle = button(current.paused ? 'Resume campaign' : 'Pause campaign',
          control => change(current.paused ? 'resume' : 'pause', control));
        plan.append(campaignToggle);
        plan.append(element('p', current.backgroundEnabled ? 'Background search is allowed.' : 'Background search is off.'));
        // Where nothing starts the worker by itself, the person still allows its work here.
        if (current.backgroundEnabled || deviceAvailable) {
          plan.append(button(current.backgroundEnabled ? 'Turn off background search' : 'Allow background search',
              () => change(current.backgroundEnabled ? 'disable_background' : 'enable_background')));
        }
        if (confirmRevoke) {
          const confirm = button('Confirm revocation', () => change('revoke'));
          confirm.dataset.confirm = '';
          plan.append(element('p', 'Revoking this revision stops new work. Existing attempts remain in the campaign history.'),
            confirm,
            button('Keep authorization', () => { confirmRevoke = false; draw(); }));
        } else {
          plan.append(button('Revoke authorization', () => {
            confirmRevoke = true;
            draw();
            body.querySelector<HTMLButtonElement>('[data-confirm]')?.focus();
          }));
        }
      }
    } else if (!busy) plan.append(element('p', 'Current campaign settings unavailable.'));
    body.append(plan);

    const worker = element('section');
    worker.append(element('h2', 'Worker on this device'),
      element('p', 'Device controls apply to all campaigns authorized to run in the background on this device.'));
    if (!device) {
      const command = deviceAvailable ? campaignState?.workerCommand : undefined;
      worker.append(element('p', command
        ? 'This system does not start the worker by itself. Start it in a terminal with this command and keep the terminal open. Press Ctrl+C there to stop it.'
          + (command.includes('.app/') ? ' Change the path if Kareero is installed somewhere else.' : '')
        : deviceAvailable ? 'Automatic start is available on an installed Windows release.' : 'Worker status unavailable.'));
      if (command) {
        const code = element('code', command);
        code.className = 'agent-verbatim';
        worker.append(code);
      }
    } else {
      const current = device;
      const registration = { missing: 'No sign-in task registered.', owned: 'Kareero sign-in task registered.',
        owned_disabled: 'Kareero sign-in task disabled in Windows.', foreign: 'Another application owns this task.',
        unavailable: 'Windows Task Scheduler is unavailable.' }[current.registration];
      worker.append(element('p', registration));
      if (current.intent === 'paused') worker.append(element('p', 'Background processing is paused on this device.'));
      if (current.registration === 'owned' && !current.installedReleaseCurrent) {
        worker.append(element('p', 'Review the current installed version before using this task.'));
      }
      worker.append(element('p', current.running ? 'Worker running.' : 'Worker stopped.'));
      const recovery = options.campaign.plan.expiresAt > Math.floor(Date.now() / 1000)
        ? workerRecoveryMessage(current, campaignState ?? undefined) : undefined;
      if (recovery) worker.append(element('p', recovery));
      if (review) {
        worker.append(element('p', `Start Kareero at sign-in for this Windows account. Installed revision ${review.installedRevision}. Check for authorized work every ${review.pollSeconds} seconds.`),
          button('Enable start at sign-in', enable), button('Cancel review', () => { review = null; draw(); }));
      } else if (!current.configured && current.registration !== 'foreign' && current.registration !== 'unavailable') {
        worker.append(button('Review start at sign-in', reviewStart));
      }
      if (current.configured && !current.running) worker.append(button('Start worker now', () => workerAction('start')));
      if (current.intent === 'enabled') worker.append(button('Pause worker on this device', () => workerAction('stop')));
      if (current.registration === 'owned' || current.registration === 'owned_disabled' || current.intent === 'preparing') {
        worker.append(button('Remove start at sign-in', () => workerAction('disable')));
      }
    }
    const end = workerEndMessage(campaignState?.report, device);
    for (const message of [...(end ? [end] : []), ...workerTroubleMessages(campaignState?.report, device)]) {
      worker.append(element('p', message));
    }
    body.append(worker);
  }
  reload();
  return () => { active = false; applyAfterSelection = undefined; focusTracking?.abort(); position?.dispose(); root.remove(); };
}
