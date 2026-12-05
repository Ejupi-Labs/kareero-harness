import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { writeSync } from 'node:fs';
import { lstat, mkdtemp, mkdir, readFile, realpath, rm } from 'node:fs/promises';
import { createServer } from 'node:https';
import { createServer as createTcpServer } from 'node:net';
import { basename, dirname, isAbsolute, join, relative, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { openHostChannelTab, observeHostChannelTab } from './chrome-qa-host-tab.mjs';
import { approvedListenerState, grantProblem, popupOfferProblem, postingProblem, reviewProblem } from './chrome-qa-attachment.mjs';
import { actionPopup, chromeQualification, digest, equalReference, extensionId, extensionRevision, extensionSha, fixtures, hostStopMatches, installReviewedCompanion, isStockPackage, peMachine, publication, seedReceipt, seederArgs, sha, statuses, validOrigin } from './installed-chrome-reader-contract.mjs';

const [installedRoot, sourceRevision, archiveSha256, companionRevision, companionArchiveSha256, companionExtensionId, invocationId] = process.argv.slice(2);
const binding = { sourceRevision, archiveSha256, companionRevision, companionArchiveSha256, companionExtensionId, invocationId };
const checks = Object.fromEntries(statuses.map(key => [key, 'NOT_RUN']));
const result = { schema: 'installed-chrome-reader-v1', sourceRevision, archiveSha256, checks };
const env = process.env;
const cli = (...args) => invoke(join(installedRoot, 'kareero-cli.exe'), args);
const children = new Set();
function report(record) { writeSync(process.stdout.fd, JSON.stringify({ ...record,binding }) + '\n'); }
function observe(check, status) {
  checks[check] = status;
  report({ schema:'installed-chrome-reader-checkpoint-v1',check,status });
}
function stop(check, reason, status = 'INCOMPLETE') { observe(check,status); result.reason = reason; throw new Error('vector stopped'); }
function pass(check) { observe(check,'PASS'); }
function recordAttachment(stage, state) {
  if (!result.attachmentProbe) return;
  result.attachmentProbe[stage] = state;
  report({schema:'installed-chrome-reader-attachment-v1',attachmentProbe:result.attachmentProbe});
}
function stopAttachment(stage, check, reason, status = 'INCOMPLETE') {
  recordAttachment(stage,reason);
  stop(check,reason,status);
}
function assert(value, check) { if (!value) stop(check, null, 'FAIL'); }
const missing = async path => !(await lstat(path).then(() => true, error => { if (error.code !== 'ENOENT') throw error; return false; }));

function invoke(file, args, input, timeout = 30_000) {
  const child = spawn(file, args, { windowsHide: true, stdio: ['pipe','pipe','pipe'], cwd: dirname(file) });
  children.add(child);
  let out = '', err = '';
  child.stdout.on('data', chunk => { out += chunk; if (out.length > 200_000) child.kill(); });
  child.stderr.on('data', chunk => { err += chunk; if (err.length > 200_000) child.kill(); });
  child.stdin.on('error', () => {});
  child.stdin.end(input === undefined ? undefined : JSON.stringify(input) + '\n');
  const timer = setTimeout(() => child.kill(), timeout);
  const completion = once(child, 'close').then(([code]) => {
    if (code !== 0) throw new Error('child failed');
    return out;
  }).finally(() => { clearTimeout(timer); children.delete(child); });
  completion.catch(() => {});
  return { completion, result: () => completion.then(JSON.parse),
    listingListener: () => poll(() => approvedListenerState(err,child.exitCode !== null || child.signalCode !== null)) };
}

async function poll(observe, milliseconds = 6000) {
  const until = Date.now() + milliseconds;
  do {
    const value = await observe();
    if (value) return value;
    await delay(100);
  } while (Date.now() < until);
  return null;
}

function below(root, path) {
  const traversal = relative(root,path);
  return traversal && !isAbsolute(traversal) && traversal !== '..' && !traversal.startsWith('..\\');
}
async function directoryIdentity(parent, path) {
  const real = await realpath(path);
  const witness = await lstat(path, { bigint: true });
  if (!below(parent,real) || real.toLowerCase() !== resolve(path).toLowerCase() || !witness.isDirectory() || witness.isSymbolicLink()) throw new Error('directory scope');
  return { real, dev:witness.dev, ino:witness.ino };
}
async function removeOwned(parent,path,witness) {
  if (!witness || !isDeepStrictEqual(await directoryIdentity(parent,path),witness)) throw new Error('directory identity');
  await rm(path,{recursive:true});
  if (!await missing(path)) throw new Error('directory still present');
}
async function input(root,path) {
  if (typeof path !== 'string' || !isAbsolute(path) || !below(root,resolve(path))) throw new Error('input scope');
  const real = await realpath(path);
  if (!below(root,real) || !(await lstat(real)).isFile()) throw new Error('input scope');
  return real;
}
async function pinned(root, entry) {
  const path = await input(root,entry?.path);
  if (!digest(entry.sha256) || sha(await readFile(path)) !== entry.sha256) throw new Error('input hash');
  return path;
}

async function serve(origin, data, config, temp) {
  const records = [];
  const server = createServer({ cert: await readFile(await input(temp,config.tlsCert)), key: await readFile(await input(temp,config.tlsKey)) }, (request,response) => {
    const route = request.url;
    records.push({ method:request.method, route, host:request.headers.host });
    const fixture = data.find(item => route === `${item.path}?view=full`);
    const body = fixture?.html ?? (route === '/qa/start' ? '<!doctype html><title>Kareero fixture start</title><h1>Fixture start</h1>' : '');
    response.writeHead(request.headers.host === new URL(origin).host && request.method === 'GET' && body ? 200 : 404,
      { 'content-type':'text/html; charset=utf-8','cache-control':'no-store','content-security-policy':"default-src 'none'; style-src 'unsafe-inline'" });
    response.end(body);
  });
  // The runner owns this socket, and Chrome still validates the server certificate.
  server.listen(443,'127.0.0.1');
  await once(server,'listening');
  return { records, close: async () => { const closed = once(server,'close'); server.close(); server.closeAllConnections(); await closed; } };
}

async function watchFixtureConnections() {
  let connections = 0;
  const listener = createTcpServer(socket => { connections++; socket.destroy(); });
  listener.listen(443,'127.0.0.1');
  await once(listener,'listening');
  return {
    connections: () => connections,
    close: () => new Promise((resolve,reject) => listener.close(error => error ? reject(error) : resolve())),
  };
}

async function run() {
  let phase = 'pairing', ownsProfile = false, browser, server, destination, owned, local, temp, profileWitness, ownedWitness;
  const profile = join(env.LOCALAPPDATA,'com.ejupilabs.kareero');
  const required = () => env.GITHUB_ACTIONS === 'true' && env.RUNNER_ENVIRONMENT === 'github-hosted' && env.RUNNER_OS === 'Windows' && env.RUNNER_ARCH === 'ARM64' && process.platform === 'win32';
  try {
    if (!required() || !isStockPackage(sourceRevision, archiveSha256) || !isAbsolute(installedRoot ?? '') ||
        !/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(invocationId ?? '')) throw new Error('runner scope');
    local = await realpath(env.LOCALAPPDATA);
    const install = await realpath(installedRoot);
    if (!below(local,install) || dirname(install) !== local || !/^KareeroPackageTest-[a-f0-9]{32}$/i.test(basename(install)) ||
        !await missing(profile) || (env.APPDATA && !await missing(join(env.APPDATA,'com.ejupilabs.kareero')))) throw new Error('runner scope');
    temp = await realpath(env.RUNNER_TEMP);
    if (!env.KAREERO_QA_CHROME_CONFIG) stop(phase,'chrome_unavailable');
    const config = await input(temp,env.KAREERO_QA_CHROME_CONFIG).then(path => readFile(path,'utf8')).then(JSON.parse).catch(() => null);
    const qualification = chromeQualification(config);
    if (!qualification) stop(phase,'chrome_unavailable');
    const pairingOnly = qualification === 'pairing';
    const hostChannelOnly = qualification === 'host_channel';
    const chrome = await pinned(temp,config.chrome).catch(() => null);
    const driver = await pinned(temp,config.puppeteer).catch(() => null);
    if (!chrome || !driver) stop(phase,'chrome_unavailable');
    if (companionRevision !== extensionRevision || companionArchiveSha256 !== extensionSha || companionExtensionId !== extensionId) stop(phase,'companion_pin_mismatch');
    const architecture = peMachine(await readFile(chrome));
    if (!architecture) stop(phase,'chrome_unavailable');
    const packagePath = await pinned(temp,{ path:config.companionZip,sha256:companionArchiveSha256 }).catch(() => null);
    if (!packagePath) stop(phase,'companion_archive_unavailable');
    let data;
    if (!pairingOnly) {
      if (!validOrigin(config.origin)) stop(phase,'fixture_unavailable');
      data = await fixtures(config.origin).catch(() => null);
      if (!data) stop(phase,'fixture_unavailable');
    }
    owned = await mkdtemp(join(temp,'kareero-chrome-reader-'));
    ownedWitness = await directoryIdentity(temp,owned);
    const extensionDir = join(owned,'companion');
    await mkdir(extensionDir);
    await invoke(join(env.SystemRoot,'System32','tar.exe'),['-xf',packagePath,'-C',extensionDir]).completion
      .catch(() => stop(phase,'companion_unpack_failed'));
    const manifest = await readFile(join(extensionDir,'manifest.json'),'utf8').then(JSON.parse).catch(() => null);
    if (typeof manifest?.key !== 'string') stop(phase,'companion_manifest_invalid');
    const id = Array.from(sha(Buffer.from(manifest.key,'base64')).slice(0,32), hex => 'abcdefghijklmnop'[parseInt(hex,16)]).join('');
    const action = actionPopup(manifest,id);
    if (!action || manifest.version !== '0.1.0' || manifest.manifest_version !== 3 ||
        !await lstat(join(extensionDir,action.leaf)).then(file => file.isFile(), () => false)) stop(phase,'companion_manifest_invalid');
    let resolver = 'MAP * ~NOTFOUND';
    if (!pairingOnly) {
      if (hostChannelOnly) {
        destination = await watchFixtureConnections().catch(() => null);
        if (!destination) stop(phase,'fixture_unavailable');
      } else {
        server = await serve(config.origin,data,config,temp).catch(() => null);
        if (!server) stop(phase,'fixture_unavailable');
      }
      resolver = `MAP ${new URL(config.origin).hostname} 127.0.0.1, ${resolver}`;
    }
    const puppeteer = await import(pathToFileURL(driver).href).then(module => module.default ?? module).catch(() => null);
    if (!puppeteer?.launch) stop(phase,'chrome_unavailable');
    browser = await puppeteer.launch({ executablePath:chrome, headless: true, pipe: true, userDataDir:join(owned,'chrome'), enableExtensions:true, timeout:15_000, protocolTimeout:10_000,
      args:['--no-proxy-server',`--host-resolver-rules=${resolver}`] }).catch(() => null);
    if (!browser) stop(phase,'chrome_launch_failed');
    const liveVersion = await browser.version().catch(() => null);
    if (!/^(?:Chrome|HeadlessChrome)\/[0-9]+(?:\.[0-9]+){3}$/.test(liveVersion)) stop(phase,'chrome_version_unavailable');
    result.browser = { version:liveVersion,architecture };
    const { extension, reason } = await installReviewedCompanion(browser,extensionDir,companionExtensionId,manifest.version);
    if (!extension) stop(phase,reason);
    result.companion = { revision:companionRevision,archiveSha256:companionArchiveSha256,archiveVersion:manifest.version,loadedVersion:extension.version,loadedExtensionId:extension.id };
    assert((await cli('browser-session','status').result()).status === 'unpaired',phase);
    assert(await missing(profile),phase);
    let refs = null;
    ownsProfile = true;
    if (config.seeder !== undefined) {
      phase = 'attachment';
      result.attachmentProbe = Object.fromEntries(
        ['seed','reference','review','grant','listener','popup','response'].map(stage => [stage,'not_run']));
      recordAttachment('seed','checking');
      const seeder = await pinned(temp,config.seeder).catch(() => null);
      if (!seeder) stopAttachment('seed',phase,'seeder_unavailable');
      const seedOutput = await invoke(seeder,seederArgs).completion.catch(() => null);
      if (!await missing(profile)) profileWitness = await directoryIdentity(local,profile);
      if (!seedOutput || !profileWitness) stopAttachment('seed',phase,'seeder_unavailable');
      try { refs = seedReceipt(seedOutput,data); }
      catch { stopAttachment('seed',phase,'seed_receipt_mismatch','FAIL'); }
      recordAttachment('seed','matched');
    }
    phase = 'pairing';
    const paired = (await cli('browser-session','pair',extension.id).result()).status === 'paired';
    const pairedWitness = await directoryIdentity(local,profile);
    assert(!profileWitness || isDeepStrictEqual(profileWitness,pairedWitness),phase);
    profileWitness = pairedWitness;
    const registration = await cli('browser-session','status').result();
    assert(paired && registration.status === 'paired' && registration.extensionId === extensionId,phase);
    pass(phase);
    if (pairingOnly) return;
    phase = 'foreground';
    let start, hostTab;
    const focused = () => start.evaluate(() => document.hasFocus() && document.visibilityState === 'visible').catch(() => false);
    if (hostChannelOnly) {
      const opened = await openHostChannelTab(browser);
      result.foregroundTab = opened.evidence;
      if (!opened.tab) stop(phase, opened.reason);
      hostTab = opened.tab;
      start = hostTab.page;
    } else {
      start = (await browser.pages())[0] ?? await browser.newPage();
      const loaded = await start.goto(config.origin + '/qa/start',{ timeout: 8000, waitUntil:'domcontentloaded' }).catch(() => null);
      if (loaded?.status() !== 200 || start.url() !== config.origin + '/qa/start') stop(phase,'fixture_unavailable');
      if (!await focused()) stop(phase,'focus_unavailable');
    }
    pass(phase);
    phase = 'attachment';
    if (!refs) stopAttachment('seed',phase,'seeder_unavailable');
    const campaign = (verb, body) => invoke(join(installedRoot,'kareero-cli.exe'),['campaign',verb],{version:1,...body}).result();
    const source = ref => { const { goalId, ...sourceRef } = ref; return campaign('posting',sourceRef); };
    recordAttachment('reference','checking');
    const original = await Promise.all(refs.map(source)).catch(() => null);
    if (!original) stopAttachment('reference',phase,'posting_unavailable');
    for (const [index,row] of original.entries()) {
      const problem = postingProblem(row,data[index],refs[index]);
      if (problem) stopAttachment('reference',phase,problem,'FAIL');
    }
    recordAttachment('reference','matched');
    const permit = async origin => {
      const worker = (await extension.workers())[0];
      return worker?.evaluate(scope => chrome.permissions.contains({ origins:[scope + '/*'] }), origin);
    };
    const popup = async () => {
      recordAttachment('popup','checking');
      let existingTargets;
      if (hostTab) {
        const reason = await observeHostChannelTab(hostTab, result.foregroundTab);
        if (reason) {
          recordAttachment('popup','tab_recheck_failed');
          stop(phase,reason);
        }
        try {
          existingTargets = new Set(browser.targets());
        } catch {
          stopAttachment('popup',phase,'popup_target_inventory_failed');
        }
      } else if (!await focused()) stopAttachment('popup',phase,'popup_focus_unavailable');
      const target = browser.waitForTarget(item => item.type() === 'page' && item.url() === action.url &&
        (!hostTab || (item.browserContext() === hostTab.context && !existingTargets.has(item))),{timeout:4500});
      target.catch(() => {});
      if (!extension.triggerAction) stopAttachment('popup',phase,'toolbar_action_failed');
      await extension.triggerAction(start).catch(() => stopAttachment('popup',phase,'toolbar_action_failed'));
      const match = await target.catch(() => null);
      if (!match) stopAttachment('popup',phase,'popup_target_unavailable');
      const page = await match.asPage().catch(() => null);
      if (!page) stopAttachment('popup',phase,'popup_target_unavailable');
      page.setDefaultTimeout(7500);
      recordAttachment('popup','opened');
      return page;
    };
    const click = async (page, selector, reason, attachmentStage) => {
      const deadline = new AbortController();
      try {
        await Promise.race([
          page.click(selector),
          delay(7500, undefined, { signal:deadline.signal }).then(() => { throw new Error('popup click deadline'); }),
        ]);
      } catch {
        if (attachmentStage) stopAttachment(attachmentStage,phase,reason);
        else stop(phase,reason);
      } finally { deadline.abort(); }
    };
    const arm = async index => {
      const reference = refs[index], expiresAt = Math.floor(Date.now()/1000)+75, grantId = randomUUID(), readId = randomUUID();
      recordAttachment('review','checking');
      const review = await campaign('review-auto-companion-read',{reference,expiresAt}).catch(() => null);
      if (!review) stopAttachment('review',phase,'review_unavailable');
      const invalidReview = reviewProblem(review,data[index],config.origin,reference);
      if (invalidReview) stopAttachment('review',phase,invalidReview,'FAIL');
      recordAttachment('review','matched');

      recordAttachment('grant','checking');
      const grant = await campaign('authorize-auto-companion-read',{reference,expiresAt,grantId,reviewDigest:review.reviewDigest}).catch(() => null);
      if (!grant) stopAttachment('grant',phase,'grant_unavailable');
      const invalidGrant = grantProblem(grant,grantId,reference);
      if (invalidGrant) stopAttachment('grant',phase,invalidGrant,'FAIL');
      recordAttachment('grant','matched');

      recordAttachment('listener','checking');
      const child = invoke(join(installedRoot,'kareero-cli.exe'),['browser-session','read-approved'],{version:1,reference,grantId,expectedGrantRevision:1,readId},24_000);
      const listener = await child.listingListener();
      if (listener !== 'ready') stopAttachment('listener',phase,listener ?? 'listener_unobserved',
        listener === 'wrong_listener_mode' ? 'FAIL' : 'INCOMPLETE');
      recordAttachment('listener','ready');
      return { child,reference,grantId,readId };
    };
    const began = await arm(0);
    let view = await popup();
    const readPopupPermission = () => view.evaluate(origin => chrome.permissions.contains({ origins:[origin + '/*'] }),config.origin)
      .catch(() => undefined);
    const requireNoSitePermission = async () => {
      const permitted = await readPopupPermission();
      if (typeof permitted !== 'boolean') stop(phase,'site_permission_unobserved');
      if (permitted) stop(phase,'site_permission_present','FAIL');
      return permitted;
    };
    const requirePopupFocus = async () => {
      if (!await view.evaluate(() => document.hasFocus() && document.visibilityState === 'visible').catch(() => false)) {
        if (phase === 'attachment') stopAttachment('popup',phase,'popup_focus_unavailable');
        stop(phase,'focus_unavailable');
      }
    };
    if (hostChannelOnly) {
      const permissionBefore = await readPopupPermission();
      if (typeof permissionBefore !== 'boolean') stopAttachment('popup',phase,'site_permission_unobserved');
      if (permissionBefore) stopAttachment('popup',phase,'site_permission_present','FAIL');
      await requirePopupFocus();
    }
    recordAttachment('response','checking');
    await click(view,'#approved-read','popup_action_failed','response');
    const offerVisible = !!await view.waitForSelector('#allow-origin',{visible:true,timeout:5000}).catch(() => null);
    const offerText = await view.$eval('#status',node => node.textContent).catch(() => null);
    const permissionAfter = hostChannelOnly ? await readPopupPermission() : false;
    const invalidOffer = popupOfferProblem(offerVisible,offerText,config.origin,permissionAfter);
    if (invalidOffer) {
      const incomplete = invalidOffer === 'popup_offer_unobserved' || invalidOffer === 'site_permission_unobserved';
      stopAttachment('response',phase,invalidOffer,incomplete ? 'INCOMPLETE' : 'FAIL');
    }
    recordAttachment('response','offer_matched');
    pass(phase);
    phase = 'deniedAccess';
    if (hostChannelOnly) {
      await requirePopupFocus();
      await click(view,'#stop','prompt_unavailable');
      if (!await view.waitForFunction(() => document.querySelector('#status')?.textContent === 'Browser session ended.',
        { timeout:5000 }).catch(() => null)) stop(phase,'prompt_unavailable');
      const denied = await began.child.result();
      const permitted = await requireNoSitePermission();
      assert(start.url() === 'about:blank',phase);
      await view.close();
      await browser.close(); browser = null;
      await destination.close();
      const connections = destination.connections();
      destination = null;
      assert(hostStopMatches(denied,began,permitted,connections),phase);
      pass(phase);
      return;
    }
    if (await permit(config.origin) !== false) stop(phase,'prompt_unavailable');
    await click(view,'#stop','prompt_unavailable');
    const denied = await began.child.result();
    assert(denied.readId === began.readId && equalReference(denied.reference,began.reference) && denied.navigation?.grantId === began.grantId && denied.navigation.dispatched === false && !denied.publication && server.records.every(row => !row.route?.startsWith('/qa/job-')),phase);
    pass(phase);
    await view.close();
    const accepted = [];
    for (const [index,entry] of data.entries()) {
      phase = index === 0 ? 'originPermission' : 'secondRead';
      const run = await arm(index);
      view = await popup();
      await click(view,'#approved-read','focus_unavailable');
      if (index === 0) {
        if (!await view.waitForSelector('#allow-origin',{visible:true,timeout:5000}).catch(() => null)) stop(phase,'prompt_unavailable');
        await click(view,'#allow-origin','prompt_unavailable').catch(() => stop(phase,'prompt_unavailable'));
        if (!await poll(() => permit(config.origin).catch(() => false),8500)) stop(phase,'prompt_unavailable');
        pass(phase);
        phase = 'firstRead';
      }
      const receipt = await run.child.result();
      if (receipt.status === 'wrong_document') stop(phase,'focus_unavailable');
      const page = await poll(async () => (await browser.pages()).find(item => item.url() === entry.citation));
      const fetched = server.records.filter(row => row.method === 'GET' && row.route === `${entry.path}?view=full`);
      assert(page && fetched.length === 1 && publication(receipt,entry,run.reference,run.readId,run.grantId),phase);
      accepted.push({ ...run,receipt });
      result.fixtureSha256 = Object.fromEntries(data.map(item => [item.id,item.hash]));
      pass(phase);
      await page.close();
    }
    assert(server.records.every(row => row.method === 'GET' && !row.route?.startsWith('/qa/apply/')),phase);
    phase = 'coldReadback';
    await browser.close(); browser = null;
    for (const [index,run] of accepted.entries()) {
      const readback = await campaign('companion-read-status',{reference:run.reference,readId:run.readId});
      const grant = await campaign('auto-companion-grant-status',{reference:run.reference,grantId:run.grantId});
      assert(isDeepStrictEqual(readback,run.receipt) && grant.readId === run.readId && equalReference(grant.reference,run.reference) &&
        isDeepStrictEqual(await source(run.reference),original[index]),phase);
    }
    pass(phase);
  } catch {
    if (checks[phase] === 'NOT_RUN') observe(phase,'FAIL');
  } finally {
    const failures = [];
    const close = async effect => { try { await effect(); } catch { failures.push(true); } };
    if (browser) await close(() => browser.close());
    for (const child of children) {
      child.kill();
      await close(async () => { if (!await poll(() => child.exitCode !== null || child.signalCode !== null,3000)) throw new Error('child alive'); });
    }
    if (server) await close(() => server.close());
    if (destination) await close(() => destination.close());
    if (ownsProfile) await close(async () => {
      const status = await cli('browser-session','status').result();
      if (status.status === 'paired' && status.extensionId === extensionId) await cli('browser-session','unpair',extensionId).result();
      if ((await cli('browser-session','status').result()).status !== 'unpaired') throw new Error('pairing still present');
      if (!await missing(profile)) await removeOwned(local,profile,profileWitness);
    });
    if (owned) await close(() => removeOwned(temp,owned,ownedWitness));
    if (failures.length) { observe('cleanup','INCOMPLETE'); result.reason ??= 'cleanup_unconfirmed'; }
    else if (owned || ownsProfile) pass('cleanup');
  }
}

await run();
report(result);
