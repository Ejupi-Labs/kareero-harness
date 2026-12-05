import { setTimeout as delay } from 'node:timers/promises';

const blankUrl = 'about:blank';

async function withinBrowserDeadline(operation) {
  const deadline = new AbortController();
  try {
    return await Promise.race([
      operation(),
      delay(12000, undefined, { signal: deadline.signal }).then(() => { throw new Error('browser deadline'); }),
    ]);
  } finally {
    deadline.abort();
  }
}

function checkTarget({ page, target, context }, evidence) {
  evidence.identity = 'invalid';
  try {
    if (!page || !target || page.isClosed() || page.target() !== target ||
        target.type() !== 'page' || target.browserContext() !== context) return 'invalid_tab_target';
  } catch {
    return 'invalid_tab_target';
  }
  try {
    if (page.url() !== blankUrl) return 'invalid_tab_target';
  } catch {
    return 'start_url_failed';
  }
  evidence.identity = 'matched';
  return null;
}

export async function observeHostChannelTab(tab, evidence) {
  evidence.focus = evidence.visibility = 'not_run';
  let reason = checkTarget(tab, evidence);
  if (reason) return reason;
  let observed;
  try {
    observed = await withinBrowserDeadline(() => tab.page.evaluate(() => ({
      url: location.href,
      visibility: document.visibilityState,
      focus: document.hasFocus(),
    })));
  } catch {
    return 'tab_observation_failed';
  }
  reason = checkTarget(tab, evidence);
  if (reason) return reason;
  if (!observed || !['visible', 'hidden'].includes(observed.visibility) ||
      typeof observed.focus !== 'boolean') return 'tab_observation_failed';
  if (observed.url !== blankUrl) {
    evidence.identity = 'invalid';
    return 'invalid_tab_target';
  }
  evidence.visibility = observed.visibility;
  evidence.focus = observed.focus ? 'focused' : 'unfocused';
  if (evidence.visibility !== 'visible') return 'tab_not_visible';
  return observed.focus ? null : 'tab_not_focused';
}

export async function openHostChannelTab(browser) {
  const evidence = {
    inventory: 'pages_ok', selection: 'not_run', identity: 'not_run', visibility: 'not_run', focus: 'not_run',
  };
  let pages = [];
  try {
    pages = await withinBrowserDeadline(() => browser.pages());
  } catch {
    evidence.inventory = 'pages_failed';
  }

  let context, targets;
  try {
    context = browser.defaultBrowserContext();
    targets = browser.targets().filter(target =>
      target.type() === 'page' && target.browserContext() === context && target.url() === blankUrl);
    if (!context) return { evidence, reason: 'target_inventory_failed' };
  } catch {
    return { evidence, reason: 'target_inventory_failed' };
  }

  let page, target;
  if (targets.length === 1) {
    evidence.selection = 'existing';
    target = targets[0];
    try {
      page = pages.find(candidate => candidate.target() === target) ??
        await withinBrowserDeadline(() => target.page());
    } catch {
      return { evidence, reason: 'existing_page_failed' };
    }
  } else {
    evidence.selection = 'created';
    try {
      page = await withinBrowserDeadline(() => browser.newPage());
      target = page.target();
    } catch {
      return { evidence, reason: 'new_page_failed' };
    }
  }

  const tab = { page, target, context };
  let reason = checkTarget(tab, evidence);
  if (reason) return { evidence, reason };
  try {
    await withinBrowserDeadline(() => page.bringToFront());
  } catch {
    return { evidence, reason: 'tab_activation_failed' };
  }
  reason = await observeHostChannelTab(tab, evidence);
  return reason ? { evidence, reason } : { evidence, tab };
}
