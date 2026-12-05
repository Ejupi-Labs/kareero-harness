import assert from 'node:assert/strict';
import { test } from 'node:test';
import { openHostChannelTab, observeHostChannelTab } from './chrome-qa-host-tab.mjs';

const reject = async () => { throw new Error('synthetic rejection'); };

function pageFor(context, { url = 'about:blank', type = 'page' } = {}) {
  const calls = [];
  const target = {
    type: () => type,
    url: () => url,
    browserContext: () => context,
    page: async () => { calls.push('page'); return page; },
  };
  const page = {
    target: () => target,
    url: () => url,
    isClosed: () => false,
    bringToFront: async () => { calls.push('activate'); },
    evaluate: async () => ({ url, visibility: 'visible', focus: true }),
  };
  return { target, page, calls };
}

function fixture() {
  const context = {};
  const initial = pageFor(context);
  const created = pageFor(context);
  const calls = [];
  const browser = {
    defaultBrowserContext: () => context,
    pages: async () => { calls.push('pages'); return [initial.page]; },
    targets: () => [initial.target],
    newPage: async () => { calls.push('new'); return created.page; },
  };
  return { context, initial, created, browser, calls };
}

test('reuses the one exact blank page in the disposable default context', async () => {
  const { context, initial, browser, calls } = fixture();
  const foreign = pageFor({});
  const other = pageFor(context, { url:'chrome-extension://synthetic/popup.html' });
  browser.targets = () => [foreign.target, other.target, initial.target];
  const result = await openHostChannelTab(browser);
  assert.equal(result.tab.page, initial.page);
  assert.deepEqual(result.evidence, {
    inventory:'pages_ok', selection:'existing', identity:'matched', visibility:'visible', focus:'focused',
  });
  assert.deepEqual(calls, ['pages']);
  assert.deepEqual(initial.calls, ['activate']);
  assert.deepEqual(foreign.calls, []);
});

test('recovers the unique owned target when broad page enumeration rejects', async () => {
  const { initial, browser, calls } = fixture();
  browser.pages = reject;
  const result = await openHostChannelTab(browser);
  assert.equal(result.tab.page, initial.page);
  assert.equal(result.evidence.inventory, 'pages_failed');
  assert.deepEqual(initial.calls, ['page', 'activate']);
  assert.deepEqual(calls, []);
});

test('creates one explicit blank tab when existing targets are ambiguous', async () => {
  const { context, initial, created, browser, calls } = fixture();
  const duplicate = pageFor(context);
  browser.targets = () => [initial.target, duplicate.target];
  const result = await openHostChannelTab(browser);
  assert.equal(result.tab.page, created.page);
  assert.equal(result.evidence.selection, 'created');
  assert.deepEqual(calls, ['pages', 'new']);
  assert.deepEqual(initial.calls, []);
  assert.deepEqual(duplicate.calls, []);
});

test('distinguishes inventory, target acquisition, new-page and selected-URL failures', async () => {
  {
    const { browser } = fixture();
    browser.pages = reject;
    browser.targets = () => { throw new Error('synthetic rejection'); };
    const result = await openHostChannelTab(browser);
    assert.equal(result.reason, 'target_inventory_failed');
    assert.equal(result.evidence.inventory, 'pages_failed');
  }
  {
    const { browser, initial } = fixture();
    browser.pages = reject;
    initial.target.page = reject;
    assert.equal((await openHostChannelTab(browser)).reason, 'existing_page_failed');
  }
  {
    const { browser } = fixture();
    browser.targets = () => [];
    browser.newPage = reject;
    assert.equal((await openHostChannelTab(browser)).reason, 'new_page_failed');
  }
  {
    const { browser, initial } = fixture();
    initial.page.url = () => { throw new Error('synthetic rejection'); };
    assert.equal((await openHostChannelTab(browser)).reason, 'start_url_failed');
    assert.deepEqual(initial.calls, []);
  }
});

test('distinguishes activation, observation and genuine focus or visibility failures', async () => {
  for (const [reason, configure] of [
    ['tab_activation_failed', page => { page.bringToFront = reject; }],
    ['tab_observation_failed', page => { page.evaluate = reject; }],
    ['tab_not_visible', page => { page.evaluate = async () => ({url:'about:blank',visibility:'hidden',focus:true}); }],
    ['tab_not_focused', page => { page.evaluate = async () => ({url:'about:blank',visibility:'visible',focus:false}); }],
  ]) {
    const { browser, initial } = fixture();
    configure(initial.page);
    const result = await openHostChannelTab(browser);
    assert.equal(result.reason, reason);
    assert.equal(result.tab, undefined);
  }
});

test('rejects a wrong URL, a replaced target and a changed document before toolbar use', async () => {
  {
    const { browser, initial } = fixture();
    initial.page.url = () => 'chrome-extension://synthetic/popup.html';
    const result = await openHostChannelTab(browser);
    assert.equal(result.reason, 'invalid_tab_target');
    assert.deepEqual(initial.calls, []);
  }
  {
    const { browser, initial, created } = fixture();
    const result = await openHostChannelTab(browser);
    initial.page.target = () => created.target;
    assert.equal(await observeHostChannelTab(result.tab,result.evidence), 'invalid_tab_target');
    assert.equal(result.evidence.identity, 'invalid');
    assert.equal(result.evidence.focus, 'not_run');
  }
  {
    const { browser, initial } = fixture();
    initial.page.evaluate = async () => ({url:'about:other',visibility:'visible',focus:true});
    const result = await openHostChannelTab(browser);
    assert.equal(result.reason, 'invalid_tab_target');
    assert.equal(result.evidence.identity, 'invalid');
  }
});
