// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { createNativeCampaignReviewedMaterial } from './native-campaign-reviewed-material';
import { activateWritingControl, writingPreferenceFixture, visibleButton } from './writing-preference-parent.test-fixture';
import type { PacketContext } from './campaign-document-packet';
import type { Invoke } from './local-goals';

const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const selection = { goalId: id(1), vacancyId: '4'.repeat(64), postingIndex: 0, revision: '5'.repeat(64) };
const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
const publication = { identity, verificationId: id(7), responseSha256: '6'.repeat(64),
  contentSha256: '7'.repeat(64), textSha256: '8'.repeat(64) };
const fact = { id: id(8), revision: id(9), kind: 'employment' as const,
  contribution: 'Préparé le stock.', source: 'Synthetic note', confirmedAt: '2026-12-01T09:00:00.000Z' };
const flush = async () => { for (let i=0;i<64;i++) await Promise.resolve(); };
const pending = () => { let resolve!: (value: unknown) => void; const promise = new Promise<unknown>(done => { resolve=done; }); return { promise, resolve }; };
const close: Array<() => void> = [];
afterEach(() => { close.splice(0).forEach(dispose => dispose()); document.body.replaceChildren(); vi.restoreAllMocks(); });

function setup(scope: 'Campaign' | 'Panta', check: () => Promise<unknown>, supplied = publication) {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const context: PacketContext = scope === 'Campaign' ? { campaignId: id(2), assessmentId: id(3), selection }
    : { pantaContextId: id(2), assessmentId: id(3), selection };
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'list_profile_facts') return { facts: [fact] };
    if (command === 'list_career_documents') return { documents: [], nextBefore: null };
    if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
    if (command === 'review_campaign_material' && (args?.input as { action?: string }).action === 'check_letter_inputs') return check();
    if (command === 'review_campaign_material' && !(args?.input as { action?: string }).action) return {};
    throw Error('Unexpected command ' + command);
  });
  const writing = writingPreferenceFixture();
  const back = vi.fn();
  const host = document.body.appendChild(document.createElement('main'));
  const view = createNativeCampaignReviewedMaterial({ context, call, onBack: back, writingPreferences: writing.adapter,
    onWritingCareerProfile: vi.fn(), letterPublication: supplied, publication: scope === 'Panta' ? publication : undefined, makeId: () => id(20) });
  view.mount(host); close.push(() => { view.dispose(); host.remove(); });
  const control = <T extends HTMLElement>(name: string) => host.querySelector<T>(`[data-material-focus="${name}"]`)!;
  const checkButton = () => visibleButton(host, 'Check model draft inputs')!;
  const language = (value: string) => { const input = control<HTMLInputElement>('language'); input.value=value; input.dispatchEvent(new Event('input',{bubbles:true})); };
  const choose = () => control<HTMLInputElement>(`fact-${fact.id}`).click();
  const checks = () => call.mock.calls.filter(([name, args]) => name === 'review_campaign_material' &&
    (args?.input as { action?: string }).action === 'check_letter_inputs');
  return { host, view, call, writing, back, context, control, checkButton, language, choose, checks };
}

it.each(['Campaign', 'Panta'] as const)('checks exact %s sources only on an explicit action', async scope => {
  const app = setup(scope, async () => ({ status: 'checked', factCount: 1, selectedBytes: 27 })); await flush();
  expect(app.checks()).toHaveLength(0);
  app.language('fr-CH'); app.choose(); await flush();
  expect(app.checks()).toHaveLength(0);
  const check = app.checkButton(); expect(check).toBeTruthy(); check.focus(); check.click(); check.click(); await flush();
  expect(app.checks()).toEqual([['review_campaign_material', { input: { action: 'check_letter_inputs',
    request: { ...app.context, kind: 'letter', language: 'fr-CH', facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative: null },
    publication } }]]);
  const status = app.host.querySelector<HTMLElement>('.letter-input-check [role="status"]')!;
  expect(status).toBeTruthy(); expect(status.textContent).toContain('1'); expect(status.textContent).toContain('27');
  expect(app.writing.open).not.toHaveBeenCalled();
  expect(app.call.mock.calls.some(([name]) => /model|generate|approval/i.test(name))).toBe(false);
  expect(app.control('review')).toBeTruthy();
});

it.each(['applicant_unavailable','source_unavailable','source_changed','ambiguous_excerpt','fact_count','fact_size','excerpt_size','vacancy_size','selection_size'] as const)(
  'shows a closed %s result without personal text or an approval', async result => {
    const app = setup('Campaign', async () => ({ status: result })); await flush();
    app.language('it'); app.choose(); app.checkButton().click(); await flush();
    const status = app.host.querySelector<HTMLElement>('.letter-input-check [role="status"]')!;
    expect(status?.textContent?.trim()).toBeTruthy();
    expect(status.textContent).not.toContain(fact.contribution);
    expect(status.textContent).not.toContain(id(7));
    expect(app.checks()).toHaveLength(1);
    expect(app.writing.open).not.toHaveBeenCalled();
    expect(app.control('review')).toBeTruthy();
  });

it.each([{ status: 'checked', factCount: 1, selectedBytes: -1 }, { status: 'checked', factCount: 1, selectedBytes: 27, private: 'do not display' },
  { status: 'unknown', detail: 'do not display' }, null])('withholds malformed source answers %#', async response => {
    const app = setup('Campaign', async () => response); await flush();
    app.language('it'); app.choose(); app.checkButton().click(); await flush();
    const status = app.host.querySelector<HTMLElement>('.letter-input-check [role="status"]')!;
    expect(status?.textContent).not.toContain('do not display');
    expect(status?.textContent).not.toMatch(/\b27\b/);
    expect(app.checks()).toHaveLength(1); expect(app.writing.open).not.toHaveBeenCalled();
  });

it('retires old checks after input ABA and does not reclaim later focus', async () => {
  const first = pending(); const app = setup('Campaign', () => first.promise); await flush();
  app.language('it'); app.choose(); const old = app.checkButton(); old.focus(); old.click(); await flush();
  app.language('fr-CH'); app.language('it');
  const target = app.control<HTMLInputElement>('language'); target.focus();
  first.resolve({ status: 'checked', factCount: 1, selectedBytes: 909 }); await flush();
  expect(document.activeElement).toBe(target);
  expect(app.host.textContent).not.toContain('909');
  expect(old.isConnected).toBe(false);
  old.click(); await flush(); expect(app.checks()).toHaveLength(1);
  app.checkButton().click(); await flush(); expect(app.checks()).toHaveLength(2);
  expect(app.control('review')).toBeTruthy();
});

it('retains the letter fields and withdraws a source read when visiting writing preferences', async () => {
  const first = pending();
  const app = setup('Campaign', () => first.promise); await flush();
  app.language('it'); app.choose(); await flush();
  const original = app.checkButton();
  const field = app.control<HTMLInputElement>('language');
  original.click(); await flush();
  const opener = activateWritingControl(app.host, 'Writing preferences'); await flush();
  activateWritingControl(app.host, 'Back to Cover letter preparation'); await flush();
  first.resolve({ status: 'checked', factCount: 1, selectedBytes: 909 }); await flush();
  expect(document.activeElement).toBe(opener);
  expect(app.control('language')).toBe(field);
  expect(field.value).toBe('it');
  expect(original.isConnected).toBe(false);
  original.click(); await flush();
  expect(app.checks()).toHaveLength(1);
  expect(app.host.textContent).not.toContain('909');
  app.checkButton().click(); await flush();
  expect(app.checks()).toHaveLength(2);
  expect(app.host.textContent).toContain('909');
});

it('does not deliver a late check after Back or allow its detached action to repeat', async () => {
  const first = pending(); const app = setup('Campaign', () => first.promise); await flush();
  app.language('it'); app.choose(); const old = app.checkButton(); old.click(); await flush();
  app.control('back').click(); app.view.dispose();
  const elsewhere = document.body.appendChild(document.createElement('button')); elsewhere.textContent='Other'; elsewhere.focus();
  first.resolve({ status: 'checked', factCount: 1, selectedBytes: 909 }); await flush();
  old.click(); await flush();
  expect(document.activeElement).toBe(elsewhere); expect(app.host.textContent).not.toContain('909');
  expect(app.checks()).toHaveLength(1); expect(app.back).toHaveBeenCalledOnce();
});

it('never checks without a supported language and an explicitly selected fact', async () => {
  const app = setup('Campaign', async () => ({ status: 'checked', factCount: 1, selectedBytes: 27 })); await flush();
  app.language('it');
  app.checkButton()?.click(); await flush();
  expect(app.checks()).toHaveLength(0);
  app.choose(); app.language('en');
  app.checkButton()?.click(); await flush();
  expect(app.checks()).toHaveLength(0);
  expect(app.control('review')).toBeTruthy();
});

it('does not repeat a held activation or let a stale source answer start a worker', async () => {
  const reply = pending(); const app = setup('Campaign', () => reply.promise); await flush();
  app.language('it'); app.choose(); const check = app.checkButton(); check.focus();
  expect(check.dispatchEvent(new KeyboardEvent('keydown',
    { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true }))).toBe(false);
  await flush(); expect(app.checks()).toHaveLength(0);
  check.click(); check.click(); await flush(); expect(app.checks()).toHaveLength(1);
  reply.resolve({ status: 'source_changed' }); await flush();
  expect(app.writing.open).not.toHaveBeenCalled();
  expect(app.call.mock.calls.some(([name]) => /model|generate|approval/i.test(name))).toBe(false);
  expect(app.control('review')).toBeTruthy();
});

it.each(['Enter', 'NumpadEnter'])('does not repeat a settled input check until %s is released', async code => {
  const app = setup('Campaign', async () => ({ status: 'checked', factCount: 1, selectedBytes: 27 }));
  await flush();
  app.language('it');
  app.choose();
  const check = app.checkButton();
  check.focus();
  async function press(shiftKey: boolean) {
    const event = new KeyboardEvent('keydown', { key: 'Enter', code, shiftKey, repeat: false, bubbles: true, cancelable: true });
    if (check.dispatchEvent(event)) check.click();
    await flush();
    return event.defaultPrevented;
  }
  expect(await press(false)).toBe(false);
  check.dispatchEvent(new KeyboardEvent('keydown', { key: 'Shift', code: 'ShiftLeft', shiftKey: true, bubbles: true }));
  expect(await press(true)).toBe(true);
  check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: code === 'Enter' ? 'NumpadEnter' : 'Enter', bubbles: true }));
  check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Shift', code: 'ShiftLeft', bubbles: true }));
  expect(await press(false)).toBe(true);
  expect(app.checks()).toHaveLength(1);
  check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code, bubbles: true }));
  expect(await press(false)).toBe(false);
  check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code, bubbles: true }));
  expect(app.checks()).toHaveLength(2);
  expect(document.activeElement).toBe(check);
});

it('does not enable the source check for a different adoption of the same Panta job', async () => {
  const app = setup('Panta', async () => ({ status: 'checked', factCount: 1, selectedBytes: 27 }),
    { ...publication, verificationId: id(90) });
  await flush();
  app.language('it');
  app.choose();
  expect(app.checkButton()).toBeFalsy();
  expect(app.checks()).toHaveLength(0);
  expect(app.control('review')).toBeTruthy();
});

it('keeps the ordinary review action usable without running a source check', async () => {
  const app = setup('Campaign', async () => ({ status: 'checked', factCount: 1, selectedBytes: 27 })); await flush();
  app.language('it'); app.choose(); app.control('review').click(); await flush();
  expect(app.checks()).toHaveLength(0);
  const ordinary = app.call.mock.calls.filter(([name, args]) => name === 'review_campaign_material' &&
    !(args?.input as { action?: string }).action);
  expect(ordinary).toHaveLength(1);
  expect(app.writing.open).not.toHaveBeenCalled();
});

it.each(['Campaign', 'Panta'] as const)('associates the unavailable %s hint and reveals the complete group on focus', async scope => {
  const app = setup(scope, async () => null); await flush();
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  for (const language of ['', 'it']) {
    if (language) app.language(language);
    const check = app.checkButton();
    const panel = check.closest<HTMLElement>('.letter-input-check')!;
    const description = panel.querySelector<HTMLElement>('p:first-child')!;
    const status = panel.querySelector<HTMLElement>('[role="status"]')!;
    expect(description.textContent).toContain('No model is contacted.');
    expect(status.textContent).toBe(language ? 'Choose at least one confirmed fact.' : 'Use it for Italian or fr-CH for Swiss French.');
    expect(check.getAttribute('aria-describedby')).toBe(description.id + ' ' + status.id);
    expect(document.getElementById(status.id)).toBe(status);
    const bottom = window.innerHeight;
    vi.spyOn(check, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, bottom - 100, 260, 74));
    vi.spyOn(panel, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, bottom - 300, 360, 370));
    scroll.mockClear();
    check.focus();
    expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 80, behavior: 'instant' });
    check.click();
    expect(app.checks()).toHaveLength(0);
  }
  app.choose();
  const check = app.checkButton();
  expect(check.getAttribute('aria-describedby')).toBe(check.parentElement!.querySelector('p')!.id);
});

it.each(['Campaign', 'Panta'] as const)('measures %s answers on activation and never scrolls on settlement', async scope => {
  const reply = pending();
  const app = setup(scope, () => reply.promise); await flush();
  app.language(scope === 'Campaign' ? 'it' : 'fr-CH'); app.choose();
  const check = app.checkButton();
  const panel = check.parentElement!;
  const status = panel.querySelector<HTMLElement>('[role="status"]')!;
  check.focus();
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  const bottom = window.innerHeight;
  vi.spyOn(check, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, bottom - 142, 460, 110));
  let answers: string[] = [];
  vi.spyOn(status, 'getBoundingClientRect').mockImplementation(() => {
    const samples = [...panel.querySelectorAll('p[aria-hidden="true"]')];
    answers = samples.map(node => node.textContent ?? '');
    return new DOMRect(10, bottom - 16, 524, samples.length ? 220 : 44);
  });
  check.click();
  expect(answers).toContain('A contribution exceeds 2,000 bytes. Choose a shorter confirmed fact.');
  expect(answers).toContain('1 confirmed fact · 12,288 of 12,288 UTF-8 bytes. Text fits. Model, full request and token limit still unchecked.');
  expect(answers).toHaveLength(14);
  expect(panel.querySelector('[aria-hidden]')).toBeNull();
  expect(panel.querySelectorAll('[role="status"]')).toHaveLength(1);
  expect(status.style.minBlockSize).toBe('220px');
  expect(status.textContent).toBe('Checking sources on this device…');
  expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 214, behavior: 'instant' });
  app.control('review').focus();
  scroll.mockClear();
  reply.resolve(scope === 'Campaign' ? { status: 'checked', factCount: 1, selectedBytes: 27 } : { status: 'fact_size' });
  await flush();
  expect(document.activeElement).toBe(app.control('review'));
  expect(status.style.minBlockSize).toBe('220px');
  expect(status.textContent).toContain(scope === 'Campaign' ? '1 confirmed fact · 27 of 12,288 UTF-8 bytes' : '2,000 bytes');
  expect(app.checks()).toHaveLength(1);
  expect(scroll).not.toHaveBeenCalled();
});

it.each(['current', 'language', 'source', 'back'])('preserves selected progress across a %s answer and rechecks ownership on release', async change => {
  const reply = pending();
  const app = setup('Campaign', () => reply.promise); await flush();
  app.language('it'); app.choose();
  const check = app.checkButton();
  check.focus(); check.click();
  const status = check.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.setStartBefore(check);
  range.setEndAfter(status);
  selection.removeAllRanges();
  selection.addRange(range);
  const initial = selection.toString();
  expect(initial).toContain('Checking sources on this device…');
  reply.resolve({ status: 'checked', factCount: 1, selectedBytes: 909 }); await flush();
  document.dispatchEvent(new Event('selectionchange'));
  expect(selection.toString()).toBe(initial);
  expect(status.textContent).toBe('Checking sources on this device…');
  if (change === 'language') { app.language('fr-CH'); app.language('it'); }
  if (change === 'source') { app.choose(); app.choose(); }
  if (change === 'back') { app.control('back').click(); app.view.dispose(); }
  selection.removeAllRanges();
  document.dispatchEvent(new Event('selectionchange'));
  if (change === 'current') {
    expect(status.textContent).toContain('909 of 12,288 UTF-8 bytes');
    expect(document.activeElement).toBe(check);
  } else {
    expect(status.textContent).not.toContain('909');
    expect(app.host.textContent).not.toContain('909');
  }
  expect(app.checks()).toHaveLength(1);
});

it.each(['Campaign', 'Panta'] as const)('protects the focused %s check on a plain press without replacing click or Tab', async scope => {
  const reply = pending();
  const app = setup(scope, () => reply.promise);
  await flush();
  app.language('it');
  app.choose();
  const button = app.checkButton();
  const group = button.parentElement!;
  const previous = app.control('review');
  expect(group.previousElementSibling).toBe(previous);
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
  const mouse = (type: string, change: MouseEventInit = {}) => button.dispatchEvent(new MouseEvent(type, {
    bubbles: true, cancelable: true, detail: 1, button: 0, buttons: 1, ...change,
  }));
  previous.focus();
  expect(mouse('mousedown')).toBe(true);
  expect(document.activeElement).toBe(previous);
  button.focus();
  for (const change of [
    {detail: 0}, {detail: 2}, {button: 2, buttons: 2}, {buttons: 3},
    {shiftKey: true}, {ctrlKey: true}, {altKey: true}, {metaKey: true},
  ]) expect(mouse('mousedown', change)).toBe(true);
  hidden.mockReturnValueOnce(true);
  expect(mouse('mousedown')).toBe(true);
  vi.mocked(document.hasFocus).mockReturnValueOnce(false);
  expect(mouse('mousedown')).toBe(true);
  button.disabled = true;
  expect(mouse('mousedown')).toBe(true);
  button.disabled = false;
  button.focus();
  button.setAttribute('aria-disabled', 'true');
  expect(mouse('mousedown')).toBe(true);
  button.removeAttribute('aria-disabled');
  const selection = document.getSelection()!;
  selection.selectAllChildren(group.querySelector('p')!);
  expect(selection.isCollapsed).toBe(false);
  expect(mouse('mousedown')).toBe(true);
  expect(selection.isCollapsed).toBe(false);
  selection.removeAllRanges();

  expect(mouse('pointerdown')).toBe(true);
  expect(mouse('mousedown')).toBe(false);
  expect(mouse('pointerup', {buttons: 0})).toBe(true);
  expect(mouse('mouseup', {buttons: 0})).toBe(true);
  expect(app.checks()).toHaveLength(0);
  expect(mouse('click', {buttons: 0})).toBe(true);
  await flush();
  expect(app.checks()).toHaveLength(1);
  expect(document.activeElement).toBe(button);
  expect(mouse('mousedown')).toBe(true);
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  reply.resolve({status: 'checked', factCount: 1, selectedBytes: 27});
  await flush();
  expect(document.activeElement).toBe(button);
  expect(group.querySelector('[role="status"]')?.textContent).toContain('27 of 12,288');
  expect(scroll).not.toHaveBeenCalled();
  // jsdom checks cancellation only. The physical visit verifies the destination.
  for (const [key, shiftKey] of [['Tab', false], ['Tab', true], ['Unidentified', true]] as const) {
    expect(button.dispatchEvent(new KeyboardEvent('keydown', {
      key, code: 'Tab', shiftKey, bubbles: true, cancelable: true,
    }))).toBe(true);
  }
  expect(app.checks()).toHaveLength(1);

  // Reconnecting the original markup cannot restore a retired binding.
  app.language('fr-CH');
  expect(group.isConnected).toBe(false);
  app.host.append(group);
  button.focus();
  expect(document.activeElement).toBe(button);
  expect(mouse('mousedown')).toBe(true);
  expect(app.checks()).toHaveLength(1);
});

function tab(target: HTMLElement, shiftKey = false, key = 'Tab') {
  return target.dispatchEvent(new KeyboardEvent('keydown', {
    bubbles: true, cancelable: true, key, code: 'Tab', shiftKey,
  }));
}

async function clickAfterTab(scope: 'Campaign' | 'Panta', read: () => Promise<unknown>) {
  const app = setup(scope, read);
  await flush();
  app.language(scope === 'Campaign' ? 'it' : 'fr-CH');
  app.choose();
  const check = app.checkButton();
  const review = app.control<HTMLButtonElement>('review');
  const answer = check.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
  vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
  const activated = vi.fn();
  review.addEventListener('click', activated);
  review.focus();
  expect(tab(review)).toBe(true);
  // jsdom does not implement Tab's default focus transfer.
  check.focus();
  check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
  const mouse = (type: string, buttons: number) => check.dispatchEvent(new MouseEvent(type, {
    bubbles: true, cancelable: true, detail: 1, button: 0, buttons,
  }));
  expect(mouse('pointerdown', 1)).toBe(true);
  expect(mouse('mousedown', 1)).toBe(false);
  expect(mouse('pointerup', 0)).toBe(true);
  expect(mouse('mouseup', 0)).toBe(true);
  expect(mouse('click', 0)).toBe(true);
  expect(app.checks()).toHaveLength(1);
  return { app, check, review, answer, activated };
}

it.each([
  ['Campaign', { status: 'checked', factCount: 1, selectedBytes: 69 }, '69 of 12,288', 'Tab'],
  ['Panta', { status: 'fact_size' }, 'A contribution exceeds 2,000 bytes.', 'Unidentified'],
  ['Panta', { status: 'checked', factCount: 1, selectedBytes: 87 }, '87 of 12,288', 'Tab'],
] as const)('returns from %s to Review without activating it after %o', async (scope, result, text, key) => {
  const reply = pending();
  const { app, check, review, answer, activated } = await clickAfterTab(scope, () => reply.promise);
  expect(check.getAttribute('aria-disabled')).toBe('true');
  expect(answer.textContent).toBe('Checking sources on this device…');
  reply.resolve(result);
  await flush();
  const settled = answer.textContent;
  expect(settled).toContain(text);
  expect(check.hasAttribute('aria-disabled')).toBe(false);
  expect(document.activeElement).toBe(check);
  const calls = app.call.mock.calls.length;
  check.dispatchEvent(new KeyboardEvent('keydown', { key: 'Shift', code: 'ShiftLeft', shiftKey: true, bubbles: true }));
  expect(tab(check, true, key)).toBe(false);
  expect(document.activeElement).toBe(review);
  review.dispatchEvent(new KeyboardEvent('keyup', { key, code: 'Tab', shiftKey: true, bubbles: true }));
  review.dispatchEvent(new KeyboardEvent('keyup', { key: 'Shift', code: 'ShiftLeft', bubbles: true }));
  expect(answer.textContent).toBe(settled);
  expect(activated).not.toHaveBeenCalled();
  expect(app.call.mock.calls).toHaveLength(calls);
  expect(app.checks()).toHaveLength(1);
  check.focus();
  expect(tab(check, true)).toBe(true);
});

it.each(['pending', 'refreshed', 'changed', 'replaced', 'intervening', 'forward', 'failure', 'unavailable', 'malformed'])(
  'leaves backward Tab native after a %s source check or navigation', async change => {
    const reply = pending();
    const { app, check, review, activated } = await clickAfterTab('Campaign', async () => {
      if (change === 'failure') throw Error('unavailable');
      return reply.promise;
    });
    if (change === 'pending') expect(tab(check, true)).toBe(true);
    if (change === 'changed') app.language('fr-CH');
    reply.resolve(change === 'malformed' ? {} : change === 'unavailable' ? { status: 'source_unavailable' }
      : { status: 'checked', factCount: 1, selectedBytes: 69 });
    await flush();
    if (change === 'refreshed') app.language('it');
    if (change === 'replaced') review.replaceWith(review.cloneNode(true));
    if (change === 'intervening') review.after(document.createElement('button'));
    if (change === 'forward') expect(tab(check)).toBe(true);
    const current = app.checkButton();
    if (change === 'changed') {
      expect(current).not.toBe(check);
      current.focus();
    }
    expect(tab(current, true)).toBe(true);
    expect(document.activeElement).toBe(current);
    expect(activated).not.toHaveBeenCalled();
    expect(app.checks()).toHaveLength(1);
  },
);

function switchType(app: ReturnType<typeof setup>, kind: 'cv' | 'letter') {
  const type = app.control<HTMLSelectElement>('kind');
  type.value = kind;
  type.dispatchEvent(new Event('change', { bubbles: true }));
}

it.each(['Campaign', 'Panta'] as const)('drops a pending %s source check when the document type changes', async scope => {
  const reply = pending();
  const app = setup(scope, () => reply.promise); await flush();
  app.language('it'); app.choose(); await flush();
  const old = app.checkButton(); old.click(); await flush();
  switchType(app, 'cv');
  expect(app.host.querySelector('.letter-input-check')).toBeNull();
  expect(visibleButton(app.host, 'Writing preferences')).toBeUndefined();
  switchType(app, 'letter');
  expect(app.host.querySelectorAll('.letter-input-check')).toHaveLength(1);
  reply.resolve({ status: 'checked', factCount: 1, selectedBytes: 909 }); await flush();
  old.click(); await flush();
  expect(app.host.textContent).not.toContain('909');
  expect(app.checks()).toHaveLength(1);
  expect(app.checkButton().hasAttribute('aria-disabled')).toBe(false);
});

it('keeps the document type while Writing preferences is open and offers the change after returning', async () => {
  const app = setup('Campaign', async () => ({ status: 'checked', factCount: 1, selectedBytes: 27 })); await flush();
  app.language('it'); app.choose(); await flush();
  activateWritingControl(app.host, 'Writing preferences'); await flush();
  const preparation = app.host.querySelector<HTMLElement>('.material-preparation')!;
  expect(preparation.hidden).toBe(true);
  switchType(app, 'cv'); await flush();
  activateWritingControl(app.host, 'Back to Cover letter preparation'); await flush();
  expect(app.host.querySelector('.material-preparation')).toBe(preparation);
  expect(preparation.hidden).toBe(false);
  expect(app.host.querySelectorAll('.letter-input-check')).toHaveLength(1);
  expect(visibleButton(app.host, 'Writing preferences')).toBeDefined();
  app.checkButton().click(); await flush();
  expect(app.checks()).toHaveLength(1);
  switchType(app, 'cv');
  expect(app.host.querySelector('.letter-input-check')).toBeNull();
  expect(visibleButton(app.host, 'Writing preferences')).toBeUndefined();
  switchType(app, 'letter');
  expect(visibleButton(app.host, 'Writing preferences')).toBeDefined();
  expect(app.checkButton()).toBeDefined();
});
