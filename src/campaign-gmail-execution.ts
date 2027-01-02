import { mountCampaignRunSettings } from './campaign-run-settings';
import { type CampaignSettingsService, type RunSettings, type WorkerState, workerEndMessage, workerRecoveryMessage } from './local-campaign-run-settings';

export type ExecutionCampaign = { goalId: string; campaignId: string; revision: number; query: string; expiresAt: number };

function campaignState(value: RunSettings, expiresAt: number) {
  if (value.revoked) return 'This campaign revision has been revoked.';
  if (expiresAt <= Math.floor(Date.now() / 1000)) return 'This campaign revision has expired.';
  if (value.paused) return 'This campaign is paused.';
  return value.backgroundEnabled ? 'Background work is allowed for this campaign.' : 'Background work is off for this campaign.';
}
function deviceState(value: PromiseSettledResult<WorkerState | null>, campaign?: RunSettings) {
  if (value.status === 'rejected') return 'Installed worker status could not be read on this device.';
  if (!value.value) return 'Automatic start on this device requires an installed Windows release.';
  const device = value.value;
  const process = device.running ? 'The installed worker is running on this device.' : 'The installed worker is stopped on this device.';
  if (device.intent === 'paused') return process + ' Device processing is paused.';
  if (device.registration === 'unavailable') return process + ' Windows Task Scheduler is unavailable.';
  if (device.registration === 'foreign') return process + ' Another application owns the sign-in task.';
  if (device.registration === 'owned_disabled') return process + ' The sign-in task is disabled in Windows.';
  if (device.registration === 'owned' && !device.installedReleaseCurrent) return process + ' The sign-in task needs review for this release.';
  const recovery = workerRecoveryMessage(device, campaign);
  return recovery ? process + ' ' + recovery : process;
}

export function createGmailExecutionView(host: HTMLElement, shell: HTMLElement, goalId: string,
  service: CampaignSettingsService, makeId: () => string, returned: (captureFocus?: () => void) => Promise<boolean | undefined>,
  focusVersion: () => number | null) {
  const doc = host.ownerDocument;
  let controls = new Map<string, Promise<RunSettings>>();
  let worker: Promise<WorkerState | null> | undefined;
  let closeSettings: (() => void) | undefined;
  const runButtons = new Map<string, HTMLButtonElement>();
  let returnFocus: { key: string; version: number } | undefined;
  let live = true;
  let busy = false;
  function reset() { controls = new Map(); worker = undefined; runButtons.clear(); returnFocus = undefined; }
  function setBusy(value: boolean) {
    busy = value;
    for (const button of runButtons.values()) button.disabled = value;
  }
  function focusRunSettings(key: string) {
    const target = runButtons.get(key);
    if (!live || returnFocus?.key !== key || !target || target.disabled || !shell.contains(target)) return;
    if (focusVersion() === returnFocus.version && !shell.hidden) target.focus();
    returnFocus = undefined;
  }
  function deviceSection() {
    const status = doc.createElement('p');
    status.setAttribute('role', 'status');
    status.textContent = 'Checking the worker on this device…';
    const generation = controls;
    worker ??= service.workerStatus();
    void Promise.allSettled([worker]).then(([result]) => {
      if (live && generation === controls && shell.contains(status)) status.textContent = deviceState(result);
    });
    return status;
  }
  function section(campaign: ExecutionCampaign, key: string) {
    const panel = doc.createElement('section');
    const heading = doc.createElement('h3');
    heading.textContent = 'Background execution';
    const status = doc.createElement('p');
    status.setAttribute('role', 'status');
    status.textContent = 'Checking this campaign and the worker on this device…';
    panel.append(heading, status);
    if (campaign.goalId !== goalId) {
      status.textContent = 'This campaign is unavailable for this goal.';
      return panel;
    }
    const scope = { goalId, campaignId: campaign.campaignId, revision: campaign.revision };
    const cacheKey = scope.campaignId + '/' + scope.revision;
    const controlKey = key + '/' + cacheKey;
    const generation = controls;
    const local = controls.get(cacheKey) ?? service.read(scope);
    controls.set(cacheKey, local);
    worker ??= service.workerStatus();
    void Promise.allSettled([local, worker]).then(([campaignRead, workerRead]) => {
      if (!live || generation !== controls || !shell.contains(panel)) return;
      const present = campaignRead.status === 'fulfilled';
      const text = present ? campaignState(campaignRead.value, campaign.expiresAt) : 'The current settings for this campaign revision could not be verified.';
      const authorized = present && campaign.expiresAt > Math.floor(Date.now() / 1000) ? campaignRead.value : undefined;
      const end = present
        ? workerEndMessage(campaignRead.value.report, workerRead.status === 'fulfilled' ? workerRead.value : null) : undefined;
      status.textContent = text + ' ' + deviceState(workerRead, authorized) + (end ? ' ' + end : '');
      if (!present) return;
      const open = doc.createElement('button');
      open.type = 'button'; open.className = 'button button-secondary'; open.textContent = 'Run settings';
      open.disabled = busy;
      open.addEventListener('click', () => {
        if (!live || busy || closeSettings || generation !== controls || !shell.contains(open) || open.closest('[hidden]')) return;
        returnFocus = undefined;
        shell.hidden = true;
        const settings = doc.createElement('div');
        host.append(settings);
        const dispose = mountCampaignRunSettings(settings, {
          campaign: { campaignId: scope.campaignId, revision: scope.revision, plan: campaign }, service, makeId,
          backLabel: 'Back to Gmail approvals',
          back: () => {
            const startedWithFocus = focusVersion() !== null;
            closeSettings?.(); closeSettings = undefined; shell.hidden = false;
            let version: number | null = null;
            const captureFocus = startedWithFocus ? () => { version = focusVersion(); } : undefined;
            void returned(captureFocus).then(restore => {
              if (!live || !restore || version === null || focusVersion() !== version) return;
              returnFocus = { key: controlKey, version };
              focusRunSettings(controlKey);
            });
          },
        });
        closeSettings = () => { dispose(); settings.remove(); };
      });
      panel.append(open);
      runButtons.set(controlKey, open);
      focusRunSettings(controlKey);
    });
    return panel;
  }
  return { section, deviceSection, reset, setBusy, dispose() { live = false; closeSettings?.(); } };
}
