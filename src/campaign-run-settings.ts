import {
  type CampaignAction, type CampaignSettingsService, type RunSettings,
  type WorkerState, type WorkerReview, type WorkerAction, workerRecoveryMessage,
} from './local-campaign-run-settings';

type CampaignSummary = { campaignId: string; revision: number; plan: {
  goalId: string; query: string; expiresAt: number; maxRuns?: number;
} };
type Options = { campaign: CampaignSummary; service: CampaignSettingsService; makeId: () => string; back: () => void; backLabel?: string;
  activityGoal?: { id: string; title: string; createdAt: string } };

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

  function button(label: string, handler: () => void) {
    const control = element('button', label);
    control.type = 'button';
    control.className = 'button button-secondary';
    control.disabled = busy;
    control.addEventListener('click', () => { if (active && !busy && root.contains(control)) handler(); });
    return control;
  }
  const refresh = button('Check run settings', reload);
  const back = button(options.backLabel ?? 'Back to search', options.back);
  const runLimit = campaign.plan.maxRuns === undefined ? '' : ` · ${campaign.plan.maxRuns} maximum runs`;
  let expires = new Date(campaign.plan.expiresAt * 1000).toLocaleString();
  root.append(heading);
  if (options.activityGoal) {
    const goal = options.activityGoal;
    const date = new Intl.DateTimeFormat(undefined, { year: 'numeric', month: 'short', day: 'numeric',
      hour: 'numeric', minute: '2-digit', timeZoneName: 'short' });
    expires = date.format(campaign.plan.expiresAt * 1000);
    const identity = element('div');
    identity.className = 'campaign-activity-references';
    identity.append(element('p', `${goal.title} · Goal saved ${date.format(new Date(goal.createdAt))}`),
      element('p', 'Goal ' + scope.goalId), element('p', 'Campaign ' + scope.campaignId));
    root.append(identity);
  }
  root.append(element('p', campaign.plan.query),
    element('p', `Revision ${scope.revision}${runLimit} · expires ${expires}`),
    notice, refresh, body, back);
  host.replaceChildren(root);
  heading.focus();

  async function perform(task: () => Promise<string>, errorText: string) {
    if (busy || !active) return;
    busy = true;
    draw();
    try {
      const message = await task();
      if (active) notice.textContent = message;
    } catch {
      if (active) notice.textContent = errorText;
    } finally {
      busy = false;
      if (active) {
        draw();
        if (doc.activeElement === doc.body) refresh.focus();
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
  function change(action: CampaignAction) {
    const previous = campaignState;
    if (!previous) return;
    void perform(async () => {
      campaignState = null;
      confirmRevoke = false;
      await service.change(scope, previous, action, options.makeId());
      campaignState = await service.read(scope);
      return 'Campaign settings updated.';
    }, 'The campaign change could not be confirmed. Check run settings.');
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
    const plan = element('section');
    plan.append(element('h2', 'This campaign'));
    if (campaignState) {
      const current = campaignState;
      plan.append(element('p', current.revoked ? 'Authorization revoked.' : current.paused ? 'Paused.' : 'Authorized.'));
      if (current.unsettled) plan.append(element('p', 'An existing search is in progress or its outcome is uncertain.'));
      if (!current.revoked) {
        plan.append(button(current.paused ? 'Resume campaign' : 'Pause campaign',
          () => change(current.paused ? 'resume' : 'pause')));
        plan.append(element('p', current.backgroundEnabled ? 'Background search is allowed.' : 'Background search is off.'));
        if (current.backgroundEnabled || device) {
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
      worker.append(element('p', deviceAvailable ? 'Automatic start is available on an installed Windows release.'
        : 'Worker status unavailable.'));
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
    body.append(worker);
  }
  reload();
  return () => { active = false; root.remove(); };
}
