// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountVerifiedOpenings, VerifiedOpeningEntryUnavailable, type VerifiedOpening, type VerifiedOpeningReader } from './verified-openings';
import { nativeVerifiedOpenings } from './native-verified-openings';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

const goal = { id: '98bf3d52-15bf-4229-9b25-5a515b79d510', title: 'Electrical engineering', aim: null, createdAt: '2026-03-05T12:00:00Z' };
const opening: VerifiedOpening = { reference: '7'.repeat(64), title: 'Firmware engineer', employer: 'Example Circuits',
  identity: { authority: 'greenhouse', tenant: 'example-circuits', postingId: '4201' },
  verificationId: '4bfde9d2-8b2f-4f15-9c80-890defeb3694', apiUrl: 'https://example.test/api/jobs/4201',
  responseSha256: 'a'.repeat(64), contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64),
  observedAt: 1760700000, sourceUrl: 'https://example.test/jobs/4201', originGoalLabel: null };
const cursor = { offset: 20, seal: 'a'.repeat(64) };
const page = (openings: VerifiedOpening[] = [opening], next: typeof cursor | null = null) =>
  ({ openings, next, unavailableSources: [] });
const flush = async () => { await Promise.resolve(); await Promise.resolve(); };
const dispose: Array<() => void> = [];
afterEach(() => {
  dispose.splice(0).forEach(close => close());
  document.body.replaceChildren();
});
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}
function mount(reader?: Partial<VerifiedOpeningReader>, backLabel = 'Back to goal', entryKey?: string,
  visit?: Parameters<typeof mountVerifiedOpenings>[7]) {
  const host = document.createElement('main');
  document.body.append(host);
  const target = mountVerifiedOpenings(host, goal, reader && {
    search: async () => page(), preview: async () => { throw new Error('Unscheduled preview'); }, ...reader,
  }, backLabel, () => {}, undefined, entryKey, visit);
  dispose.push(target.dispose);
  const button = (text: string) => Array.from(host.querySelectorAll('button')).find(b => b.textContent === text)!;
  return { host, button, input: host.querySelector('input')!, close: target.dispose };
}

it('keeps the query and returns a local hold when the current entry has no qualified reader', async () => {
  const { host, input } = mount();
  input.value = 'Câblage';
  input.form!.requestSubmit();
  await flush();
  expect(input.value).toBe('Câblage');
  expect(host.querySelector('[role=status]')?.textContent).toContain('current applicant could not be confirmed');
  expect(host.querySelector('li')).toBeNull();
  expect(host.textContent).toContain('Career profile');
  expect(input.form?.hidden).toBe(true);
});

it('withdraws pending results when the person edits the query or the goal view closes', async () => {
  const late = deferred<ReturnType<typeof page>>();
  const { host, input, close } = mount({ search: () => late.promise });
  input.focus(); input.value = 'Embedded';
  input.dispatchEvent(new Event('input'));
  late.resolve(page());
  await flush();
  expect(host.textContent).not.toContain('Example Circuits');
  expect(document.activeElement).toBe(input);
  input.form!.requestSubmit();
  close();
  await flush();
  expect(host.textContent).not.toContain('Example Circuits');
});

it('preserves later focus when the final continuation or an exact Back read finishes', async () => {
  const last = deferred<ReturnType<typeof page>>();
  const back = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(last.promise).mockReturnValueOnce(back.promise);
  const { input, button, host } = mount({ search });
  await flush();
  const next = button('Next page of verified openings');
  next.focus(); next.click(); input.focus();
  last.resolve(page()); await flush();
  expect(document.activeElement).toBe(input);
  button('Review opening').click(); await flush();
  button('Back to search results').click(); input.focus();
  back.resolve(page()); await flush();
  expect(document.activeElement).toBe(input);
  expect(host.textContent).not.toContain('Originally verified for');
});

it('withholds a crossed exact preview and never displays the returned citation', async () => {
  const crossed = { ...opening.identity, postingId: '4202' };
  const { host, button } = mount({
    preview: async () => ({ status: 'available', opening, observation: {
      ...opening, identity: crossed, verificationId: 'different', textSha256: 'd'.repeat(64), text: 'Different publication text.',
    } }),
  });
  await flush(); button('Review opening').click(); await flush();
  expect(host.querySelector('blockquote')).toBeNull();
  expect(host.textContent).not.toContain('Different publication text.');
  expect(host.textContent).toContain('could not be read');
});

it('discards a delayed preview after Back and focuses the results heading when the original row disappears', async () => {
  const response = deferred<Awaited<ReturnType<VerifiedOpeningReader['preview']>>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockResolvedValueOnce(page([]));
  const { host, button } = mount({ search, preview: () => response.promise });
  await flush(); button('Review opening').click();
  button('Back to search results').click(); await flush();
  expect(document.activeElement?.textContent).toBe('Search results');
  response.resolve({ status: 'available', opening, observation: { ...opening, verificationId: 'original', textSha256: 'c'.repeat(64), text: 'Late text.' } });
  await flush();
  expect(host.querySelector('blockquote')).toBeNull();
  expect(host.textContent).toContain('Your selected opening is no longer available on this page');
});

it.each([
  ['expired', 'expired'], ['newer_verified', 'newer revision'], ['refresh_inconclusive', 'inconclusive'],
  ['provenance_unavailable', 'could not be confirmed'],
  ['posting_changed', 'changed since Kareero read it'], ['posting_closed', 'may have moved to another address'],
] as const)('reports the original %s hold without changing the saved goal or query', async (reason, wording) => {
  const { host, input, button } = mount({ preview: async () => ({ status: 'held', reason }) });
  input.value = 'Engineer'; input.form!.requestSubmit();
  await flush(); button('Review opening').click(); await flush();
  expect(host.textContent).toContain(wording);
  expect(host.querySelector('blockquote')).toBeNull();
  button('Back to search results').click();
  await flush();
  expect(input.value).toBe('Engineer');
});

it('retains the page when a person focuses one of its rows during continuation', async () => {
  const response = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(response.promise).mockResolvedValueOnce(page([]));
  const { host, button } = mount({ search });
  await flush();
  const next = button('Next page of verified openings');
  const row = button('Review opening');
  next.focus(); next.click(); row.focus();
  response.resolve(page([])); await flush();
  expect(document.activeElement).toBe(row);
  expect(host.textContent).toContain('Current page retained');
  expect(next.hidden).toBe(false);
  next.focus(); next.click(); await flush();
  expect(document.activeElement?.textContent).toBe('Search results');
  expect(next.hidden).toBe(true);
});

it.each([
  ['original URL and observation time', { sourceUrl: 'https://example.test/jobs/replaced', observedAt: opening.observedAt + 1 }],
  ['original verification ID', { verificationId: '4c398cdf-166c-400f-adce-fef4684926ac' }],
  ['original API URL', { apiUrl: 'https://example.test/api/jobs/replaced' }],
  ['original response digest', { responseSha256: 'd'.repeat(64) }],
  ['original content digest', { contentSha256: 'd'.repeat(64) }],
  ['original text digest', { textSha256: 'd'.repeat(64) }],
] as const)('refuses a self-consistent same-posting preview when its %s differs from the selected row', async (_, changed) => {
  const replacement = { ...opening, ...changed };
  const { host, button } = mount({ preview: async () => ({ status: 'available', opening: replacement,
    observation: { ...replacement, text: 'Replacement publication text.' } }) });
  await flush(); button('Review opening').click(); await flush();
  expect(host.querySelector('blockquote')).toBeNull();
  expect(host.textContent).not.toContain('Replacement publication text.');
  expect(host.textContent).toContain('could not be read');
});

it('preserves the later focused row and exposes a fresh search when its pending continuation is rejected', async () => {
  let reject!: () => void;
  const pending = new Promise<ReturnType<typeof page>>((_, fail) => { reject = () => fail('stale_revision'); });
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(pending).mockResolvedValueOnce(page([]));
  const { host, button } = mount({ search });
  await flush();
  const next = button('Next page of verified openings'), row = button('Review opening');
  next.focus(); next.click(); row.focus();
  reject(); await flush();
  expect(document.activeElement).toBe(row);
  expect(button('Review opening')).toBe(row);
  expect(next.hidden).toBe(true);
  expect(host.querySelector('[role=status]')?.textContent).toContain('could not be read');
  button('Restart search').click(); await flush();
  expect(search.mock.calls.at(-1)).toEqual([{ terms: '', continuation: null }]);
  expect(host.textContent).toContain('No verified openings match');
});

it('retires old Review actions on a stale continuation and admits the refreshed first page only', async () => {
  const preview = vi.fn<VerifiedOpeningReader['preview']>().mockRejectedValue(new Error('Read held'));
  let reject!: () => void;
  const nextPage = new Promise<ReturnType<typeof page>>((_, fail) => { reject = () => fail('stale_revision'); });
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(nextPage).mockResolvedValueOnce(page([opening]));
  const { host, button } = mount({ search, preview });
  await flush();
  const prior = button('Review opening');
  button('Next page of verified openings').click();
  prior.focus();
  reject(); await flush();
  expect(document.activeElement).toBe(prior);
  expect(prior.getAttribute('aria-disabled')).toBe('true');
  expect(prior.getAttribute('aria-describedby')).toBe(host.querySelector('[role=status]')?.id);
  expect(host.querySelector('[role=status]')?.textContent).toContain('Review is unavailable');
  prior.click(); await flush();
  expect(preview).not.toHaveBeenCalled();
  button('Restart search').click(); await flush();
  const current = button('Review opening');
  expect(current).not.toBe(prior);
  expect(current.hasAttribute('aria-disabled')).toBe(false);
  prior.click(); current.click(); await flush();
  expect(preview).toHaveBeenCalledTimes(1);
  expect(preview).toHaveBeenCalledWith({ reference: opening.reference });
});

it('retries the exact next page after a busy read while keeping the prior review unavailable', async () => {
  const preview = vi.fn<VerifiedOpeningReader['preview']>().mockRejectedValue(new Error('Read held'));
  let reject!: () => void;
  const pending = new Promise<ReturnType<typeof page>>((_, fail) => { reject = () => fail('review_unavailable'); });
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(pending).mockResolvedValueOnce(page([opening]));
  const { host, button } = mount({ search, preview });
  await flush();
  const next = button('Next page of verified openings'), prior = button('Review opening');
  next.focus(); next.click(); prior.focus();
  reject(); await flush();
  expect(document.activeElement).toBe(prior);
  expect(prior.getAttribute('aria-disabled')).toBe('true');
  expect(host.querySelector('[role=status]')?.textContent).toContain('Retry Next');
  prior.click(); await flush();
  expect(preview).not.toHaveBeenCalled();
  expect(button('Next page of verified openings')).toBe(next);
  next.focus(); next.click(); await flush();
  expect(search.mock.calls.slice(-2)).toEqual(Array(2).fill([{ terms: '', continuation: cursor }]));
  const current = button('Review opening');
  expect(current).not.toBe(prior);
  expect(current.hasAttribute('aria-disabled')).toBe(false);
  prior.click(); current.click(); await flush();
  expect(preview).toHaveBeenCalledTimes(1);
});

it('distinguishes an unavailable local read from an empty search and keeps retry possible', async () => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockRejectedValueOnce(new Error('unavailable')).mockResolvedValueOnce(page([]));
  const { host, input, button } = mount({ search });
  await flush();
  expect(host.querySelector('[role=status]')?.textContent).toContain('could not be read');
  expect(input.form?.hidden).toBe(false);
  expect(input.type).toBe('text');
  expect(input.labels?.[0]?.textContent).toBe('Title or employer');
  expect(host.querySelector('[role=region][aria-label="Search results"]')).not.toBeNull();
  input.value = 'Câblage'; button('Search verified openings').click(); await flush();
  expect(search.mock.calls.at(-1)).toEqual([{ terms: 'Câblage', continuation: null }]);
  expect(host.querySelector('[role=status]')?.textContent).toContain('No verified openings match');
});

it('keeps the existing page and selected text when an asynchronous next page arrives', async () => {
  const response = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(response.promise);
  const { host, button } = mount({ search });
  await flush();
  button('Next page of verified openings').click();
  const selection = document.getSelection()!;
  selection.selectAllChildren(host.querySelector('li p')!);
  const chosenText = selection.toString();
  response.resolve(page([])); await flush();
  expect(selection.toString()).toBe(chosenText);
  expect(host.querySelector('[role=status]')?.textContent).toContain('Current page retained');
});


it('keeps unavailable source explanations in the same live answer as the search outcome', async () => {
  const { host } = mount({ search: async () => ({ ...page([]), unavailableSources: ['expired', 'refresh_inconclusive'] }) });
  await flush();
  const status = host.querySelector('[role=status]')?.textContent;
  expect(status).toContain('Some sources are unavailable');
  expect(status).toContain('Some stored postings were withheld because their verification expired.');
  expect(status).toContain('Some stored postings were withheld because the latest source check was inconclusive.');
  expect(status).not.toContain('No verified openings match');
});

it('excludes native assessment capabilities and origin-private observations from the ordinary reader', async () => {
  const child: SavedGoalFeatureEntry<'verified_openings'> = {
    feature: 'verified_openings', useCurrent: work => work('child'), returnToParent: () => undefined, close: () => {},
  };
  const privateOpening = { ...opening, originGoalLabel: 'Unrelated private goal' };
  const call = vi.fn().mockResolvedValueOnce(page([privateOpening])).mockResolvedValueOnce({ status: 'available',
    opening: privateOpening, observation: { ...opening, text: 'Public posting text.' } });
  const native = nativeVerifiedOpenings(child, call)!;
  expect(native.history).toBeUndefined();
  expect(native.assessment).toBeUndefined();
  await expect(native.search({ terms: '', continuation: null })).rejects.toThrow('unavailable');
  await expect(native.preview({ reference: opening.reference })).rejects.toThrow('unavailable');
  expect(call).toHaveBeenCalledTimes(2);
});


it('retires the native reader after a serialized stale refusal, even if an earlier read succeeds later', async () => {
  const child: SavedGoalFeatureEntry<'verified_openings'> = { feature: 'verified_openings',
    useCurrent: work => work('child'), returnToParent: () => undefined, close: () => {} };
  const earlier = deferred<ReturnType<typeof page>>();
  const call = vi.fn().mockReturnValueOnce(earlier.promise).mockRejectedValueOnce('stale_parent');
  const reader = nativeVerifiedOpenings(child, call)!;
  const old = reader.search({ terms: 'first', continuation: null });
  await expect(reader.search({ terms: 'second', continuation: null })).rejects.toBeInstanceOf(VerifiedOpeningEntryUnavailable);
  earlier.resolve(page());
  await expect(old).rejects.toBeInstanceOf(VerifiedOpeningEntryUnavailable);
  await expect(reader.search({ terms: 'retry', continuation: null })).rejects.toBeInstanceOf(VerifiedOpeningEntryUnavailable);
  expect(call).toHaveBeenCalledTimes(2);
});

it('retires the mounted evidence when an older request reports the entry lost', async () => {
  let reject!: () => void;
  const old = new Promise<ReturnType<typeof page>>((_, fail) => { reject = () => fail(new VerifiedOpeningEntryUnavailable()); });
  const search = vi.fn<VerifiedOpeningReader['search']>().mockReturnValueOnce(old).mockResolvedValueOnce(page([opening], cursor));
  const { host, input, button } = mount({ search });
  input.value = 'Firmware'; input.form!.requestSubmit(); await flush();
  expect(host.querySelector('li')).not.toBeNull();
  reject(); await flush();
  expect(host.querySelector('li')).toBeNull();
  expect(host.textContent).toContain('Career profile');
  expect(input.value).toBe('Firmware');
  expect(input.readOnly).toBe(true);
  expect(button('Search verified openings').hidden).toBe(true);
  input.form!.requestSubmit(); await flush();
  expect(search).toHaveBeenCalledTimes(2);
});

it.each(['wheel', 'touchmove', 'PageUp'] as const)('retains the page after later %s reading intent', async event => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(pending.promise).mockResolvedValueOnce(page([]));
  const { host, button } = mount({ search });
  await flush();
  const next = button('Next page of verified openings'); next.focus(); next.click();
  if (event === 'PageUp') window.dispatchEvent(new KeyboardEvent('keydown', { key: event }));
  else window.dispatchEvent(new Event(event));
  pending.resolve(page([])); await flush();
  expect(host.querySelector('li')).not.toBeNull();
  expect(next.hidden).toBe(false);
  expect(document.activeElement).toBe(next);
  next.click(); await flush();
  expect(search.mock.calls.at(-1)).toEqual([{ terms: '', continuation: cursor }]);
  expect(host.querySelector('li')).toBeNull();
});

it('does not restore the old selected row after the reader wheels while returning from preview', async () => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockReturnValueOnce(pending.promise);
  const { button } = mount({ search });
  await flush(); button('Review opening').click(); await flush(); button('Back to search results').click();
  window.dispatchEvent(new Event('wheel'));
  pending.resolve(page()); await flush();
  expect(document.activeElement?.textContent).toBe('Search results');
});

it.each([false, true])('distinguishes unchanged scroll notification from an away-and-back movement (%s)', async moved => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(pending.promise);
  const { host, button } = mount({ search });
  await flush();
  const next = button('Next page of verified openings'); next.focus(); next.click();
  const position = Object.getOwnPropertyDescriptor(window, 'scrollY')!;
  try {
    if (moved) Object.defineProperty(window, 'scrollY', { configurable: true, value: 64 });
    window.dispatchEvent(new Event('scroll'));
    if (moved) Object.defineProperty(window, 'scrollY', position);
    window.dispatchEvent(new Event('scroll'));
    pending.resolve(page([])); await flush();
    expect(next.hidden).toBe(!moved);
    expect(!!host.querySelector('li')).toBe(moved);
  } finally { Object.defineProperty(window, 'scrollY', position); }
});


it('separates withheld source reasons from the displayed current rows', async () => {
  const { host } = mount({ search: async () => ({ ...page(), unavailableSources: ['expired', 'provenance_unavailable'] }) });
  await flush();
  expect(host.querySelector('li')).not.toBeNull();
  const status = host.querySelector('[role=status]')?.textContent;
  expect(status).toBe('Showing 1 opening, number 1. Some other stored postings were withheld because their verification expired. '
    + 'Some other stored postings were withheld because their original verification could not be confirmed.');
});

it('keeps the focused control in place but restarts instead of retrying an explicitly invalid cursor', async () => {
  let reject!: () => void;
  const pending = new Promise<ReturnType<typeof page>>((_, fail) => { reject = () => fail('stale_revision'); });
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(pending).mockResolvedValueOnce(page([]));
  const { host, button } = mount({ search });
  await flush();
  const next = button('Next page of verified openings'); next.focus(); next.click();
  window.dispatchEvent(new Event('wheel'));
  reject(); await flush();
  expect(document.activeElement).toBe(next);
  expect(next.hidden).toBe(false);
  expect(next.textContent).toBe('Restart search from first page');
  expect(host.querySelector('li')).not.toBeNull();
  next.click(); await flush();
  expect(search.mock.calls.at(-1)).toEqual([{ terms: '', continuation: null }]);
  expect(host.querySelector('li')).toBeNull();
});


it.each(['field', 'button'] as const)('names the settled explicit search from the %s and uses only the focused outcome', async source => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const { host, input, button } = mount({ search: async () => page(Array.from({ length: 20 }, () => opening), cursor) });
  try {
    await flush();
    expect(host.querySelectorAll('li')).toHaveLength(0);
    expect(host.querySelector('[role=status]')?.textContent).toBe('Reading verified openings…');
    for (let turn = 0; turn < 4; turn++) await vi.advanceTimersToNextTimerAsync();
    expect(host.querySelectorAll('li')).toHaveLength(20);
  } finally { vi.useRealTimers(); }
  const heading = host.querySelector('#verified-opening-results-heading')!;
  const status = host.querySelector('[role=status]')!;
  expect(document.activeElement?.textContent).toBe('Previously verified openings Showing 20 openings, numbers 1 to 20.');
  expect(status.getAttribute('aria-live')).toBe('off');
  const submit = button('Search verified openings');
  (source === 'field' ? input : submit).focus();
  if (source === 'field') input.form!.requestSubmit(); else submit.click();
  await flush();
  expect(document.activeElement).toBe(heading);
  expect(heading.getAttribute('aria-describedby')).toBe(status.id);
  expect(status.textContent).toContain('20 openings');
  expect(status.textContent).toContain('1 to 20');
  expect(status.getAttribute('aria-live')).toBe('off');
  const region = host.querySelector('.verified-opening-results')!;
  expect(region.getAttribute('aria-label')).toBe('Search results');
  expect(region.hasAttribute('aria-labelledby')).toBe(false);
});

it.each(['Back to goal', 'Back to agent session'])('includes an owned final continuation answer in the focused heading from %s', async backLabel => {
  const finalOpening = { ...opening, reference: '8'.repeat(64), identity: { ...opening.identity, postingId: '4221' },
    apiUrl: 'https://example.test/api/jobs/4221', sourceUrl: 'https://example.test/jobs/4221' };
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockResolvedValueOnce({ ...page([finalOpening]), unavailableSources: ['expired', 'expired', 'provenance_unavailable'] });
  const { host, button } = mount({ search }, backLabel);
  await flush();
  const next = button('Next page of verified openings');
  const answer = 'Showing 1 opening, number 21. Some other stored postings were withheld because their verification expired. '
    + 'Some other stored postings were withheld because their original verification could not be confirmed.';
  const destination = host.querySelector('#verified-opening-results-heading')!;
  const arrivals = vi.fn(() => destination.textContent);
  destination.addEventListener('focus', arrivals);
  next.focus(); next.click(); await flush();
  const status = host.querySelector('[role=status]')!;
  expect(document.activeElement).toBe(destination);
  expect(arrivals).toHaveBeenCalledTimes(1);
  expect(arrivals.mock.results[0].value).toBe('Last page ' + answer);
  expect(destination.tagName).toBe('H2');
  expect(destination.textContent).toBe('Last page ' + answer);
  expect(destination.hasAttribute('aria-describedby')).toBe(false);
  expect(destination.hasAttribute('aria-label')).toBe(false);
  expect(destination.hasAttribute('aria-labelledby')).toBe(false);
  expect(destination.contains(status)).toBe(true);
  expect(status.tagName).toBe('SPAN');
  expect(status.id).toBe('verified-opening-results-status');
  expect(status.textContent).toBe(answer);
  expect(status.getAttribute('aria-live')).toBe('off');
  expect(host.querySelectorAll('[role=status]')).toHaveLength(1);
  const region = host.querySelector('.verified-opening-results')!;
  expect(region.getAttribute('aria-label')).toBe('Search results');
  expect(region.hasAttribute('aria-labelledby')).toBe(false);
  expect(host.querySelector('#verified-opening-results-name')?.textContent).toBe('Last page');
  expect(button('Review opening').dataset.reference).toBe(finalOpening.reference);
  expect(next.hidden).toBe(true);
  expect(search).toHaveBeenCalledTimes(2);
});

it.each(['Enter', 'Space', 'pointer'] as const)('presents the multiple final matches only on the owned %s arrival', async activation => {
  const final = [opening, { ...opening, reference: '8'.repeat(64), identity: { ...opening.identity, postingId: '4221' },
    apiUrl: 'https://example.test/api/jobs/4221', sourceUrl: 'https://example.test/jobs/4221' }];
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor)).mockResolvedValueOnce(page(final));
  const { host, button } = mount({ search }); await flush();
  const heading = host.querySelector('#verified-opening-results-heading')!;
  const next = button('Next page of verified openings');
  const arrival = vi.fn(); heading.addEventListener('focus', arrival);
  next.focus();
  if (activation !== 'pointer') next.dispatchEvent(new KeyboardEvent('keydown', { key: activation === 'Space' ? ' ' : 'Enter', code: activation, bubbles: true }));
  else {
    next.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    expect(search).toHaveBeenCalledTimes(1);
    next.dispatchEvent(new Event('pointerup', { bubbles: true }));
  }
  next.click(); await flush();
  if (activation !== 'pointer') {
    expect(document.activeElement).toBe(next);
    expect(heading.textContent).toBe('Search results');
    next.dispatchEvent(new KeyboardEvent('keyup', { key: activation === 'Space' ? ' ' : 'Enter', code: activation, bubbles: true }));
    await flush();
  }
  expect(document.activeElement).toBe(heading);
  expect(heading.textContent).toBe('Last page Showing 2 openings, numbers 21 to 22.');
  expect(heading.querySelector('[role=status]')?.getAttribute('aria-live')).toBe('off');
  expect(arrival).toHaveBeenCalledTimes(1);
  expect(search).toHaveBeenCalledTimes(2);
});

it.each(['edit', 'search', 'preview and Back', 'dispose'] as const)('retires the final heading text on %s without a stale description', async action => {
  const finalOpening = { ...opening, reference: '8'.repeat(64), identity: { ...opening.identity, postingId: '4221' },
    apiUrl: 'https://example.test/api/jobs/4221', sourceUrl: 'https://example.test/jobs/4221' };
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockResolvedValueOnce(page([finalOpening])).mockResolvedValueOnce(action === 'preview and Back' ? page([finalOpening]) : page([opening]));
  const preview = vi.fn<VerifiedOpeningReader['preview']>().mockResolvedValue({ status: 'available', opening: finalOpening,
    observation: { ...finalOpening, text: 'Original verified text.' } });
  const { host, button, input, close } = mount({ search, preview }); await flush();
  const next = button('Next page of verified openings'); next.focus(); next.click(); await flush();
  const heading = host.querySelector('#verified-opening-results-heading')!;
  expect(heading.querySelector('[role=status]')?.textContent).toBe('Showing 1 opening, number 21.');
  expect(heading.querySelector('#verified-opening-results-name')?.textContent).toBe('Last page');
  if (action === 'edit' || action === 'search') {
    input.focus(); input.value = 'Firmware'; input.setSelectionRange(1, 4);
    input.dispatchEvent(new Event('input'));
    expect(document.activeElement).toBe(input);
    expect([input.selectionStart, input.selectionEnd]).toEqual([1, 4]);
    if (action === 'search') { input.form!.requestSubmit(); await flush(); }
  } else if (action === 'preview and Back') {
    button('Review opening').click(); await flush();
    expect(preview).toHaveBeenCalledExactlyOnceWith({ reference: finalOpening.reference });
    expect(host.querySelector('blockquote')?.textContent).toBe('Original verified text.');
    expect(heading.querySelector('[role=status]')).toBeNull();
    button('Back to search results').click();
    const pendingStatus = host.querySelector('#verified-opening-results-status')!;
    expect(heading.textContent).toBe('Search results');
    expect(pendingStatus.textContent).toBe('Reading verified openings…');
    await flush();
    const returnedStatus = host.querySelector('#verified-opening-results-status')!;
    expect(returnedStatus).not.toBe(pendingStatus);
    expect(returnedStatus.tagName).toBe('P');
    expect(returnedStatus.textContent).toBe('Showing 1 opening, number 21.');
    expect(returnedStatus.previousElementSibling).toBe(heading);
    expect(search).toHaveBeenLastCalledWith({ terms: '', continuation: cursor });
    expect(document.activeElement).toBe(button('Review opening'));
  } else close();
  const status = host.querySelector('#verified-opening-results-status')!;
  expect(heading.textContent).toBe('Search results');
  expect(host.querySelector('.verified-opening-results')?.getAttribute('aria-label')).toBe('Search results');
  expect(heading.contains(status)).toBe(false);
  expect(host.querySelectorAll('#verified-opening-results-status')).toHaveLength(1);
  if (action === 'edit' || action === 'search') expect(status.textContent).not.toContain('number 21');
  if (action === 'search') expect(heading.getAttribute('aria-describedby')).toBe(status.id);
  else expect(heading.hasAttribute('aria-describedby')).toBe(false);
  if (action === 'dispose') expect(status.getAttribute('aria-live')).toBe('off');
});

it('publishes the ordinary Back answer with a fresh visible status after revalidating the selected page', async () => {
  const returned = deferred<Awaited<ReturnType<VerifiedOpeningReader['search']>>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockResolvedValueOnce(page([opening])).mockReturnValueOnce(returned.promise);
  const { host, button } = mount({ search }); await flush();
  const next = button('Next page of verified openings');
  next.focus(); next.click(); await flush();
  button('Review opening').click(); await flush();
  button('Back to search results').click();
  const heading = host.querySelector('#verified-opening-results-heading')!;
  const pendingStatus = host.querySelector('#verified-opening-results-status')!;
  expect(heading.textContent).toBe('Search results');
  expect(pendingStatus.textContent).toBe('Reading verified openings…');
  returned.resolve({ ...page([opening]), unavailableSources: ['expired', 'expired'] });
  await flush();
  const answer = host.querySelector('#verified-opening-results-status')!;
  expect(answer).not.toBe(pendingStatus);
  expect(answer.previousElementSibling).toBe(heading);
  expect(answer.getAttribute('role')).toBe('status');
  expect(answer.textContent).toBe('Showing 1 opening, number 21. Some other stored postings were withheld because their verification expired.');
  expect(search).toHaveBeenLastCalledWith({ terms: '', continuation: cursor });
  expect(search).toHaveBeenCalledTimes(3);
  expect(document.activeElement).toBe(button('Review opening'));
});

it.each(['later focus', 'new query', 'unfocused activation', 'nonfinal continuation'] as const)('keeps the ordinary result semantics for %s', async activity => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor)).mockReturnValueOnce(pending.promise);
  const { host, button, input } = mount({ search }); await flush();
  const next = button('Next page of verified openings');
  if (activity !== 'unfocused activation') next.focus();
  next.click();
  if (activity === 'later focus') input.focus();
  if (activity === 'new query') { input.focus(); input.value = 'Other'; input.dispatchEvent(new Event('input')); }
  pending.resolve(page([opening], activity === 'nonfinal continuation' ? { ...cursor, offset: 40 } : null)); await flush();
  const heading = host.querySelector('#verified-opening-results-heading')!;
  const status = host.querySelector('#verified-opening-results-status')!;
  expect(heading.textContent).toBe('Search results');
  expect(host.querySelector('.verified-opening-results')?.getAttribute('aria-label')).toBe('Search results');
  expect(heading.contains(status)).toBe(false);
  expect(host.querySelectorAll('[role=status]')).toHaveLength(1);
  if (activity === 'new query') expect(status.textContent).not.toContain('number 21');
  if (activity === 'later focus' || activity === 'new query') expect(document.activeElement).toBe(input);
});


it.each(['selection', 'wheel', 'blur', 'later focus'] as const)('does not publish an owned nonempty final answer after held Next and %s', async activity => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor)).mockReturnValueOnce(pending.promise);
  const { host, button, input } = mount({ search }); await flush();
  const next = button('Next page of verified openings');
  const oldRow = host.querySelector('li')!;
  next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); next.click();
  pending.resolve(page([opening])); await flush();
  if (activity === 'selection') document.getSelection()!.selectAllChildren(oldRow);
  else if (activity === 'wheel') window.dispatchEvent(new Event('wheel'));
  else if (activity === 'blur') window.dispatchEvent(new Event('blur'));
  else input.focus();
  const selection = document.getSelection()!.toString();
  next.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await flush();
  const heading = host.querySelector('#verified-opening-results-heading')!;
  expect(heading.textContent).toBe('Search results');
  expect(heading.querySelector('[role=status]')).toBeNull();
  expect(host.querySelector('li')).toBe(oldRow);
  expect(next.hidden).toBe(false);
  expect(document.activeElement).toBe(activity === 'later focus' ? input : next);
  expect(document.getSelection()!.toString()).toBe(selection);
  expect(search).toHaveBeenCalledTimes(2);
});


it.each(['focus and return', 'selection', 'wheel', 'Tab', 'composition'] as const)('leaves a later %s in control of a delayed explicit search', async activity => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockReturnValueOnce(pending.promise);
  const { host, input, button } = mount({ search });
  await flush();
  input.value = 'Firmware';
  input.focus(); input.form!.requestSubmit();
  if (activity === 'focus and return') { button('Back to goal').focus(); input.focus(); }
  if (activity === 'selection') input.setSelectionRange(0, 3);
  if (activity === 'wheel') window.dispatchEvent(new Event('wheel'));
  if (activity === 'Tab') input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
  if (activity === 'composition') input.dispatchEvent(new CompositionEvent('compositionstart'));
  pending.resolve(page([])); await flush();
  expect(document.activeElement).toBe(input);
  const status = host.querySelector('[role=status]')!;
  expect(status.textContent).toBe('No verified openings match this search.');
  expect(status.getAttribute('aria-live')).toBe('polite');
  expect(host.querySelector('#verified-opening-results-heading')?.hasAttribute('aria-describedby')).toBe(false);
  if (activity === 'selection') expect(input.selectionEnd).toBe(3);
});

it('names the retryable domain failure at an uninterrupted deliberate search', async () => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockRejectedValueOnce('review_unavailable');
  const { host, input } = mount({ search });
  await flush(); input.value = 'Firmware'; input.focus(); input.form!.requestSubmit(); await flush();
  const status = host.querySelector('[role=status]')!;
  const heading = host.querySelector('#verified-opening-results-heading')!;
  expect(document.activeElement).toBe(heading);
  expect(heading.getAttribute('aria-describedby')).toBe(status.id);
  expect(status.textContent).toContain('could not be read');
  expect(status.getAttribute('aria-live')).toBe('off');
  expect(input.value).toBe('Firmware');
});


it('retires unresolved spoken search feedback and ignores a disposed form', async () => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockReturnValueOnce(pending.promise);
  const { host, input, close } = mount({ search });
  await flush(); input.focus(); input.form!.requestSubmit();
  close();
  pending.resolve(page([])); await flush();
  input.form!.requestSubmit(); await flush();
  expect(search).toHaveBeenCalledTimes(2);
  expect(host.querySelector('[role=status]')?.getAttribute('aria-live')).toBe('off');
  expect(host.textContent).not.toContain('No verified openings match');
  expect(document.activeElement).toBe(input);
});


it('prepares the visible first answer before its only feature-heading focus', async () => {
  const pending = deferred<ReturnType<typeof page>>();
  const { host } = mount({ search: () => pending.promise });
  const heading = host.querySelector('h1')!;
  const arrivals = vi.fn(() => ({ text: heading.textContent, description: heading.getAttribute('aria-describedby'),
    status: heading.querySelector('[role=status]')?.textContent, live: heading.querySelector('[role=status]')?.getAttribute('aria-live') }));
  heading.addEventListener('focus', arrivals);
  expect(document.activeElement).not.toBe(heading);
  expect(host.querySelector('[role=status]')?.textContent).toContain('Reading');
  pending.resolve(page()); await flush();
  const status = host.querySelector('[role=status]')!;
  const answer = 'Showing 1 opening, number 1.';
  expect(document.activeElement).toBe(heading);
  expect(arrivals).toHaveBeenCalledTimes(1);
  expect(arrivals.mock.results[0].value).toEqual({ text: 'Previously verified openings ' + answer,
    description: null, status: answer, live: 'off' });
  expect(heading.textContent).toBe('Previously verified openings ' + answer);
  expect(heading.hasAttribute('aria-label')).toBe(false);
  expect(heading.hasAttribute('aria-describedby')).toBe(false);
  expect(status.getAttribute('aria-live')).toBe('off');
  expect(status.hasAttribute('hidden')).toBe(false);
  expect(status.tagName).toBe('SPAN');
  const section = host.querySelector('.verified-openings')!;
  const title = heading.querySelector(':scope > span');
  expect(section.getAttribute('aria-labelledby')).not.toBe(heading.id);
  expect(title?.id).toBe(section.getAttribute('aria-labelledby'));
  expect(title?.textContent).toBe('Previously verified openings');
  expect(title?.hasAttribute('tabindex')).toBe(false);
  expect(heading.hasAttribute('aria-labelledby')).toBe(false);
  expect(heading.contains(status)).toBe(true);
  expect(heading.nextElementSibling?.textContent).toContain(goal.title);
  expect(section.querySelectorAll('[role=status]')).toHaveLength(1);
  expect(section.querySelector('.verified-opening-results')?.getAttribute('aria-label')).toBe('Search results');
});

it.each(['release', 'selection', 'wheel', 'composition', 'later focus', 'dispose'] as const)('settles an initial held Enter and respects %s before the one arrival', async activity => {
  const response = deferred<Awaited<ReturnType<VerifiedOpeningReader['search']>>>();
  const { host, input, close } = mount({ search: () => response.promise }, 'Back to goal', 'Enter');
  const heading = host.querySelector('h1')!;
  const arrival = vi.fn(); heading.addEventListener('focus', arrival);
  const answer = 'Showing 1 opening, number 1. Some other stored postings were withheld because their verification expired.';
  response.resolve({ ...page(), unavailableSources: ['expired', 'expired'] }); await flush();
  const status = host.querySelector('[role=status]')!;
  expect(status.textContent).toBe(answer);
  expect(heading.textContent).toBe('Previously verified openings');
  expect(heading.nextElementSibling).toBe(status);
  expect(arrival).not.toHaveBeenCalled();
  if (activity === 'selection') {
    const range = document.createRange(); range.selectNodeContents(status);
    document.getSelection()!.removeAllRanges(); document.getSelection()!.addRange(range);
    document.dispatchEvent(new Event('selectionchange'));
  }
  if (activity === 'wheel') window.dispatchEvent(new Event('wheel'));
  if (activity === 'composition') input.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
  if (activity === 'later focus') input.focus();
  if (activity === 'dispose') close();
  document.body.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await flush();
  if (activity === 'release') {
    expect(document.activeElement).toBe(heading);
    expect(heading.textContent).toBe('Previously verified openings ' + answer);
    expect(heading.querySelector('[role=status]')).toBe(status);
    expect(status.textContent).toBe(answer);
    expect(arrival).toHaveBeenCalledTimes(1);
  } else {
    expect(arrival).not.toHaveBeenCalled();
    expect(heading.textContent).toBe('Previously verified openings');
    expect(status.textContent).toBe(answer);
    expect(status.parentElement).not.toBe(heading);
    if (activity === 'selection') {
      expect(document.getSelection()?.toString()).toBe(answer);
      document.getSelection()?.removeAllRanges();
    }
  }
});

it.each(['edit', 'search', 'next', 'preview and Back', 'dispose'] as const)('retires the first heading composition on %s and preserves later result ownership', async activity => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce({ ...page([opening], cursor), unavailableSources: ['expired'] })
    .mockResolvedValue({ ...page(), unavailableSources: [] });
  const { host, input, button, close } = mount({ search }); await flush();
  const heading = host.querySelector('h1')!;
  expect(heading.textContent).toContain('verification expired.');
  const firstStatus = heading.querySelector('[role=status]')!;
  if (activity === 'edit') { input.focus(); input.value = 'Changed'; input.dispatchEvent(new Event('input')); }
  if (activity === 'search') { input.focus(); input.form!.requestSubmit(); }
  if (activity === 'next') { const next = button('Next page of verified openings'); next.focus(); next.click(); }
  if (activity === 'preview and Back') { button('Review opening').click(); await flush(); button('Back to search results').click(); }
  if (activity === 'dispose') close();
  await flush();
  expect(heading.textContent).toBe('Previously verified openings');
  expect(heading.hasAttribute('aria-describedby')).toBe(false);
  expect(heading.querySelector('[role=status]')).toBeNull();
  if (activity !== 'dispose') expect(host.querySelectorAll('[role=status]')).toHaveLength(1);
  if (activity === 'next') expect(host.querySelector('#verified-opening-results-name')?.textContent).toBe('Last page');
  else if (activity !== 'preview and Back') expect(host.querySelector('[role=status]')).toBe(firstStatus);
});

it('uses Tab while the first answer is pending and never steals the newer field', async () => {
  const initial = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockReturnValueOnce(initial.promise).mockResolvedValueOnce(page([]));
  const { host, input } = mount({ search });
  document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
  expect(document.activeElement).toBe(input);
  input.value = 'new'; input.dispatchEvent(new Event('input'));
  input.form!.requestSubmit(); await flush();
  initial.resolve(page()); await flush();
  expect(host.querySelector('h1')?.hasAttribute('aria-describedby')).toBe(false);
  expect(host.querySelector('[role=status]')?.textContent).toBe('No verified openings match this search.');
  expect(search).toHaveBeenCalledTimes(2);
});

it.each(['search', 'next'] as const)('settles data but awaits the activating Enter release before a %s heading arrival', async action => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor)).mockResolvedValueOnce(page([]));
  const { host, input, button } = mount({ search });
  await flush();
  const control = action === 'search' ? input : button('Next page of verified openings');
  control.focus(); control.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
  if (action === 'search') input.form!.requestSubmit(); else control.click();
  await flush();
  const heading = host.querySelector('#verified-opening-results-heading')!;
  const status = host.querySelector('[role=status]')!;
  expect(document.activeElement).toBe(control);
  expect(status.textContent).toBe(action === 'search' ? 'No verified openings match this search.' : 'The next page is ready. Release the activation key to continue.');
  control.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
  await flush();
  expect(document.activeElement).toBe(heading);
  expect(heading.getAttribute('aria-describedby')).toBe(status.id);
  expect(status.getAttribute('aria-live')).toBe('off');
});


it('does not consume ordinary repeated spaces while editing the search', async () => {
  const { input } = mount({}); await flush(); input.focus();
  input.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true }));
  const repeat = new KeyboardEvent('keydown', { key: ' ', code: 'Space', repeat: true, bubbles: true, cancelable: true });
  input.dispatchEvent(repeat);
  expect(repeat.defaultPrevented).toBe(false);
});

it('keeps focus on a later action across a held final page activation', async () => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor)).mockResolvedValueOnce(page([]));
  const { host, button } = mount({ search }); await flush();
  const next = button('Next page of verified openings');
  const exit = button('Back to goal');
  next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); next.click(); await flush();
  next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })); exit.focus();
  exit.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await flush();
  expect(document.activeElement).toBe(exit);
  expect(next.hidden).toBe(false);
  expect(host.querySelector('li')).not.toBeNull();
  expect(host.querySelector('#verified-opening-results-heading')?.hasAttribute('aria-describedby')).toBe(false);
});


it.each(['wheel', 'selection', 'blur before reply', 'blur after reply'] as const)('preserves the current page during held Next after %s', async activity => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor)).mockReturnValueOnce(pending.promise);
  const { host, button } = mount({ search }); await flush();
  const next = button('Next page of verified openings');
  const row = host.querySelector('li')!;
  next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); next.click();
  if (activity === 'blur before reply') window.dispatchEvent(new Event('blur'));
  pending.resolve(page([])); await flush();
  if (activity === 'wheel') window.dispatchEvent(new Event('wheel'));
  if (activity === 'selection') document.getSelection()!.selectAllChildren(row);
  if (activity === 'blur after reply') window.dispatchEvent(new Event('blur'));
  next.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await flush();
  expect(row.isConnected).toBe(true);
  expect(next.hidden).toBe(false);
  expect(document.activeElement).toBe(next);
  expect(host.querySelector('[role=status]')?.textContent).toContain('Current page retained');
});


it('prevents a second submit from the same held Enter but admits a new edited search after release', async () => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockReturnValueOnce(pending.promise).mockResolvedValueOnce(page([]));
  const { host, input } = mount({ search }); await flush();
  input.focus(); input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
  input.form!.requestSubmit(); input.form!.requestSubmit(); await flush();
  expect(search).toHaveBeenCalledTimes(2);
  input.value = 'new term'; input.dispatchEvent(new Event('input'));
  input.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); input.form!.requestSubmit();
  input.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await flush();
  pending.resolve(page()); await flush();
  expect(search).toHaveBeenCalledTimes(3);
  expect(input.value).toBe('new term');
  expect(host.querySelector('[role=status]')?.textContent).toBe('No verified openings match this search.');
});

it.each(['wheel', 'dispose'] as const)('settles the original held Next with an overlapping Space and later %s', async activity => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor)).mockResolvedValue(page([]));
  const { host, button, close } = mount({ search }); await flush();
  const next = button('Next page of verified openings');
  next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); next.click(); await flush();
  next.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true }));
  if (activity === 'wheel') window.dispatchEvent(new Event('wheel')); else close();
  next.dispatchEvent(new KeyboardEvent('keyup', { key: ' ', code: 'Space', bubbles: true, cancelable: true }));
  next.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true })); await flush();
  expect(search).toHaveBeenCalledTimes(2);
  expect(host.querySelector('li')).not.toBeNull();
  if (activity === 'wheel') {
    expect(next.getAttribute('aria-disabled')).toBe('false');
    expect(document.activeElement).toBe(next);
    expect(host.querySelector('[role=status]')?.textContent).toContain('Current page retained');
    next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); next.click();
    next.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await flush();
    expect(search).toHaveBeenCalledTimes(3);
    expect(host.querySelector('li')).toBeNull();
  } else {
    expect(host.querySelector('[role=status]')?.getAttribute('aria-live')).toBe('off');
  }
});


it.each(['field', 'button'] as const)('materializes a current empty %s query with Edit search before the described arrival', async action => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockResolvedValueOnce(page([]));
  const { host, input, button } = mount({ search }); await flush();
  const prior = host.querySelector('[role=status]')!;
  const heading = host.querySelector('#verified-opening-results-heading')!;
  const arrivals: Array<[boolean, string | null, string | null]> = [];
  heading.addEventListener('focus', () => {
    const answer = host.querySelector('[role=status]')!;
    arrivals.push([answer !== prior, heading.getAttribute('aria-describedby'), answer.nextElementSibling?.textContent ?? null]);
  });
  input.value = 'No match'; input.dispatchEvent(new Event('input'));
  if (action === 'field') { input.focus(); input.form!.requestSubmit(); }
  else { const submit = button('Search verified openings'); submit.focus(); submit.click(); }
  await flush();
  const status = host.querySelector('[role=status]')!;
  const edit = button('Edit search');
  expect(arrivals).toEqual([[true, status.id, 'Edit search']]);
  expect(host.querySelectorAll('[role=status]')).toHaveLength(1);
  expect(status.textContent).toBe('No verified openings match this search.');
  expect(status.getAttribute('aria-live')).toBe('off');
  expect(status.nextElementSibling).toBe(edit);
  edit.focus(); edit.click();
  expect(document.activeElement).toBe(input);
  expect(input.value).toBe('No match');
  expect(search).toHaveBeenCalledTimes(2);
  input.value = 'changed'; input.dispatchEvent(new Event('input'));
  const exit = button('Back to goal'); exit.focus(); edit.click();
  expect(document.activeElement).toBe(exit);
  expect(edit.isConnected).toBe(false);
  expect(heading.hasAttribute('aria-describedby')).toBe(false);
});

it.each(['unfiltered', 'withheld', 'continuation', 'unavailable', 'withdrawal'] as const)('does not offer Edit search on a %s outcome', async kind => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([]));
  if (kind === 'withheld') search.mockResolvedValueOnce({ ...page([]), unavailableSources: ['expired'] });
  else if (kind === 'continuation') search.mockResolvedValueOnce(page([], cursor));
  else if (kind === 'unavailable') search.mockRejectedValueOnce('review_unavailable');
  else if (kind === 'withdrawal') search.mockRejectedValueOnce(new VerifiedOpeningEntryUnavailable());
  else search.mockResolvedValueOnce(page([]));
  const { host, input, button } = mount({ search }); await flush();
  expect(button('Edit search')).toBeUndefined();
  input.value = kind === 'unfiltered' ? '   ' : 'No match';
  input.focus(); input.form!.requestSubmit(); await flush();
  expect(button('Edit search')).toBeUndefined();
  expect(host.querySelectorAll('[role=status]')).toHaveLength(1);
});

it('keeps a later focus while a deliberate empty answer settles and retires its obsolete action on a fresh result', async () => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockReturnValueOnce(pending.promise).mockResolvedValueOnce(page());
  const { host, input, button } = mount({ search }); await flush();
  input.value = 'No match'; input.focus(); input.form!.requestSubmit();
  const exit = button('Back to goal'); exit.focus();
  pending.resolve(page([])); await flush();
  const edit = button('Edit search');
  expect(edit.isConnected).toBe(true);
  expect(document.activeElement).toBe(exit);
  expect(host.querySelector('[role=status]')?.getAttribute('aria-live')).toBe('polite');
  input.focus(); input.form!.requestSubmit(); await flush();
  expect(edit.isConnected).toBe(false);
  expect(host.querySelector('li')).not.toBeNull();
  exit.focus(); edit.click(); expect(document.activeElement).toBe(exit);
});


it('uses submitted terms rather than later field contents to qualify an empty answer', async () => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockReturnValueOnce(pending.promise);
  const { host, input, button } = mount({ search }); await flush();
  input.focus(); input.value = ''; input.form!.requestSubmit();
  input.value = 'not submitted';
  pending.resolve(page([])); await flush();
  expect(search.mock.calls.at(-1)?.[0].terms).toBe('');
  expect(button('Edit search')).toBeUndefined();
  expect(host.querySelector('[role=status]')?.textContent).toBe('No verified openings match this search.');
});


it('prepares the held empty result while preserving a later Edit search arrival', async () => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockResolvedValueOnce(page([]));
  const { host, input, button } = mount({ search }); await flush();
  input.value = 'No match'; input.focus(); input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
  input.form!.requestSubmit(); await flush();
  const heading = host.querySelector('#verified-opening-results-heading')!;
  const edit = button('Edit search');
  expect(edit.isConnected).toBe(true);
  expect(document.activeElement).toBe(input);
  input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })); edit.focus();
  edit.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true })); await flush();
  expect(document.activeElement).toBe(edit);
  expect(heading.hasAttribute('aria-describedby')).toBe(false);
  edit.click(); expect(document.activeElement).toBe(input);
  expect(input.value).toBe('No match');
  expect(search).toHaveBeenCalledTimes(2);
});


it('puts the first complete answer beside its feature heading before the preserved goal explanation', async () => {
  const { host } = mount({ search: async () => ({ ...page([opening], cursor), unavailableSources: ['expired'] }) }); await flush();
  const heading = host.querySelector('h1')!;
  const status = host.querySelector('[role=status]')!;
  expect(heading.contains(status)).toBe(true);
  expect(heading.nextElementSibling?.textContent).toContain(goal.title);
  expect(status.textContent).toContain('verification expired');
  expect(document.activeElement).toBe(heading);
});

it('groups complete visible primary facts and the review action ahead of source metadata even when posting IDs collide', async () => {
  const another = { ...opening, reference: '8'.repeat(64), identity: { ...opening.identity, tenant: 'another-employer' } };
  const { host } = mount({ search: async () => page([opening, another]) }); await flush();
  const rows = Array.from(host.querySelectorAll('li'));
  for (const [index, row] of rows.entries()) {
    const primary = row.querySelector('.verified-opening-row-primary')!;
    const review = row.querySelector('button')!;
    const selected = index === 0 ? opening : another;
    expect(primary.contains(review)).toBe(true);
    expect(primary.textContent).toContain(selected.title);
    expect(primary.textContent).toContain(selected.employer);
    expect(primary.textContent).toContain(selected.identity.postingId);
    expect(primary.textContent).toContain(selected.identity.tenant);
    expect(primary.nextElementSibling?.textContent).toContain('Verified');
    expect(review.getAttribute('aria-label')).toContain(selected.identity.authority + ' / ' + selected.identity.tenant);
  }
});

it('reveals an ordinary review identity together with its action without a second focus', async () => {
  const { host, button } = mount({}); await flush();
  const review = button('Review opening');
  const primary = host.querySelector<HTMLElement>('.verified-opening-row-primary')!;
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  const groupBounds = vi.spyOn(primary, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, -100, 440, 350));
  const actionBounds = vi.spyOn(review, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, 180, 200, 70));
  try {
    review.focus();
    expect(document.activeElement).toBe(review);
    expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: -110, behavior: 'instant' });
    scroll.mockClear();
    button('Back to goal').focus();
    groupBounds.mockReturnValue(new DOMRect(30, -900, 440, 1150));
    review.focus();
    expect(scroll).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(review);
  } finally { scroll.mockRestore(); groupBounds.mockRestore(); actionBounds.mockRestore(); }
});


// Model the layout movement using the actual first answer's DOM ownership.
// All rectangles are relative to the simulated scrolling client, like real measurements.
function searchGeometry(host: HTMLElement, input: HTMLInputElement, height = 480, offset = 0,
  beforeFieldTop = 107, afterFieldTop = 0) {
  const form = input.form!;
  const label = form.querySelector('label')!;
  const submit = form.querySelector('button')!;
  const next = Array.from(host.querySelectorAll('button')).find(b => b.textContent === 'Next page of verified openings')!;
  const heading = host.querySelector('h1')!;
  const status = () => host.querySelector<HTMLElement>('[role=status]')!;
  const initialScroll = 500;
  let position = initialScroll;
  const oldScroll = Object.getOwnPropertyDescriptor(window, 'scrollY')!;
  const oldViewport = Object.getOwnPropertyDescriptor(window, 'visualViewport');
  Object.defineProperty(window, 'scrollY', { configurable: true, get: () => position });
  Object.defineProperty(window, 'visualViewport', { configurable: true, value: { offsetTop: offset, height } });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options: ScrollToOptions | number, y?: number) => {
    const top = typeof options === 'number' ? y : options.top;
    if (top !== undefined) position = top;
  });
  const fieldTop = () => (heading.contains(status()) ? beforeFieldTop : afterFieldTop) + initialScroll - position;
  const snapshots: Array<{ inHeading: boolean; rows: number; nextHidden: HTMLButtonElement['hidden']; live: string | null }> = [];
  const fieldBounds = vi.spyOn(input, 'getBoundingClientRect').mockImplementation(() => {
    snapshots.push({ inHeading: heading.contains(status()), rows: host.querySelectorAll('li').length,
      nextHidden: next.hidden, live: status().getAttribute('aria-live') });
    return new DOMRect(38, fieldTop(), 524, 98);
  });
  const labelBounds = vi.spyOn(label, 'getBoundingClientRect').mockImplementation(() => new DOMRect(38, fieldTop() - 77, 524, 49));
  const submitBounds = vi.spyOn(submit, 'getBoundingClientRect').mockImplementation(() => new DOMRect(38, fieldTop() + 129, 462, 97));
  const formBounds = vi.spyOn(form, 'getBoundingClientRect').mockImplementation(() => new DOMRect(38, fieldTop() - 77, 524, 303));
  return { form, label, submit, next, heading, scroll, snapshots, status, position: () => position,
    moveByPerson(distance: number) {
      position += distance;
      window.dispatchEvent(new Event('wheel'));
      window.dispatchEvent(new Event('scroll'));
    },
    restore() {
      fieldBounds.mockRestore(); labelBounds.mockRestore(); submitBounds.mockRestore(); formBounds.mockRestore(); scroll.mockRestore();
      Object.defineProperty(window, 'scrollY', oldScroll);
      if (oldViewport) Object.defineProperty(window, 'visualViewport', oldViewport);
      else Reflect.deleteProperty(window, 'visualViewport');
    } };
}

function expectSearchEdges(element: HTMLElement, height: number, offset = 0) {
  const box = element.getBoundingClientRect();
  expect(box.top).toBeGreaterThanOrEqual(offset + 10);
  expect(box.bottom).toBeLessThanOrEqual(offset + height - 10);
  expect(box.left).toBeGreaterThanOrEqual(10);
  expect(box.right).toBeLessThanOrEqual(590);
}

it.each([['Back to goal', 'field'], ['Back to agent session', 'button']] as const)(
  'keeps the full search visible after its first edit from %s and submits from the %s', async (backLabel, method) => {
    const initial = Array.from({ length: 20 }, (_, i) => ({ ...opening, reference: String(i).padStart(64, '0') }));
    const search = vi.fn<VerifiedOpeningReader['search']>()
      .mockResolvedValueOnce({ ...page(initial, cursor), unavailableSources: ['expired'] })
      .mockResolvedValue(page([opening]));
    const preview = vi.fn<VerifiedOpeningReader['preview']>().mockResolvedValue({
      status: 'available', opening, observation: { ...opening, text: 'Original posting.' },
    });
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const { host, input, button } = mount({ search, preview }, backLabel);
    try {
      await flush();
      for (let turn = 0; turn < 4; turn++) await vi.advanceTimersToNextTimerAsync();
      expect(host.querySelectorAll('li')).toHaveLength(20);
    } finally { vi.useRealTimers(); }
    const layout = searchGeometry(host, input);
    try {
      const firstStatus = layout.status();
      expect(layout.heading.contains(firstStatus)).toBe(true);
      expect(firstStatus.textContent).toContain('Showing 20 openings, numbers 1 to 20.');
      expect(firstStatus.textContent).toContain('verification expired');
      expect(input.labels?.[0]).toBe(layout.label);
      input.focus();
      expectSearchEdges(layout.label, 480);
      expectSearchEdges(input, 480);
      expectSearchEdges(layout.submit, 480);
      expect(layout.scroll).not.toHaveBeenCalled();
      layout.snapshots.length = 0;

      const focus = vi.spyOn(input, 'focus');
      try {
        input.value = 'F'; input.setSelectionRange(1, 1);
        input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: 'F' }));
        expect(layout.scroll).toHaveBeenCalledExactlyOnceWith({ top: 413, behavior: 'instant' });
        expect(layout.snapshots).toEqual([{ inHeading: false, rows: 0, nextHidden: true, live: 'off' }]);
        expectSearchEdges(input, 480);
        expectSearchEdges(layout.label, 480);
        expectSearchEdges(layout.submit, 480);
        expect(document.activeElement).toBe(input);
        expect(input.value).toBe('F');
        expect(input.selectionStart).toBe(1);
        expect(input.selectionEnd).toBe(1);
        expect(host.querySelector('input')).toBe(input);
        expect(input.labels?.[0]).toBe(layout.label);
        expect(layout.status()).toBe(firstStatus);
        expect(firstStatus.textContent).toBe('Search to read matching verified openings.');
        expect(firstStatus.getAttribute('aria-live')).toBe('off');
        expect(layout.heading.textContent).toBe('Previously verified openings');
        expect(host.querySelector('li')).toBeNull();
        expect(layout.next.hidden).toBe(true);
        expect(search).toHaveBeenCalledTimes(1);
        expect(preview).not.toHaveBeenCalled();

        input.value = 'Firmware'; input.setSelectionRange(8, 8);
        input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: 'irmware' }));
        expect(layout.scroll).toHaveBeenCalledTimes(1);
        expectSearchEdges(input, 480);
        expectSearchEdges(layout.label, 480);
        expectSearchEdges(layout.submit, 480);
        expect(input.selectionStart).toBe(8);
        expect(input.selectionEnd).toBe(8);
        expect(input.value).toBe('Firmware');
        expect(document.activeElement).toBe(input);
        expect(focus).not.toHaveBeenCalled();
        expect(search).toHaveBeenCalledTimes(1);
      } finally { focus.mockRestore(); }

      if (method === 'field') {
        input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
        layout.form.requestSubmit();
        input.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
      } else {
        const previous = layout.position();
        layout.submit.focus();
        expectSearchEdges(layout.submit, 480);
        expect(layout.position()).toBe(previous);
        layout.submit.click();
      }
      await flush();
      expect(search).toHaveBeenCalledTimes(2);
      expect(search).toHaveBeenLastCalledWith({ terms: 'Firmware', continuation: null });
      expect(document.activeElement).toBe(host.querySelector('#verified-opening-results-heading'));
      expect(layout.status().textContent).toBe('Showing 1 opening, number 1.');
      expect(layout.status().getAttribute('aria-live')).toBe('off');
      expect(host.querySelectorAll('[role=status]')).toHaveLength(1);
      const review = button('Review opening');
      const actionName = review.getAttribute('aria-label');
      review.focus(); review.click(); await flush();
      expect(preview).toHaveBeenCalledExactlyOnceWith({ reference: opening.reference });
      expect(host.querySelector('blockquote')?.textContent).toBe('Original posting.');
      button('Back to search results').click(); await flush();
      expect(search).toHaveBeenCalledTimes(3);
      expect(search).toHaveBeenLastCalledWith({ terms: 'Firmware', continuation: null });
      expect(document.activeElement).toBe(button('Review opening'));
      expect(button('Review opening').getAttribute('aria-label')).toBe(actionName);
      expect(input.value).toBe('Firmware');
    } finally { layout.restore(); }
  });

it.each([
  { name: 'label and field when the whole form is too tall', height: 220, offset: 0, before: 107, after: 0, top: 413, label: true },
  { name: 'field outline when the label also cannot fit', height: 150, offset: 0, before: 32, after: 0, top: 490, label: false },
  { name: 'form within an offset viewport', height: 480, offset: 35, before: 142, after: 0, top: 378, label: true },
  { name: 'already fitting form', height: 480, offset: 0, before: 197, after: 90, top: 500, label: true },
  { name: 'form trailing edge beyond the viewport', height: 480, offset: 0, before: 197, after: 300, top: 556, label: true },
])('reveals only the missing distance for the $name after editing', async ({ height, offset, before, after, top, label }) => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValue(page());
  const { host, input } = mount({ search }); await flush();
  const layout = searchGeometry(host, input, height, offset, before, after);
  try {
    input.focus();
    expect(layout.scroll).not.toHaveBeenCalled();
    input.value = 'F'; input.setSelectionRange(1, 1);
    input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: 'F' }));
    expect(layout.position()).toBe(top);
    if (top === 500) expect(layout.scroll).not.toHaveBeenCalled();
    else expect(layout.scroll).toHaveBeenCalledExactlyOnceWith({ top, behavior: 'instant' });
    expectSearchEdges(input, height, offset);
    if (label) expectSearchEdges(layout.label, height, offset);
    if (height === 480) expectSearchEdges(layout.submit, height, offset);
    expect(document.activeElement).toBe(input);
    expect(search).toHaveBeenCalledTimes(1);
  } finally { layout.restore(); }
});

it.each([
  { operation: 'replacement', inputType: 'insertReplacementText', value: 'New firmware', range: [0, 3], direction: 'backward' },
  { operation: 'composition', inputType: 'insertCompositionText', value: '電気', range: [2, 2], direction: 'none' },
  { operation: 'paste', inputType: 'insertFromPaste', value: 'Firmware validation', range: [9, 9], direction: 'none' },
  { operation: 'clearing', inputType: 'deleteContentBackward', value: '', range: [0, 0], direction: 'none' },
] as const)('preserves the native input node, selection and focus on $operation', async ({ operation, inputType, value, range, direction }) => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValue(page());
  const { host, input } = mount({ search }); await flush();
  const layout = searchGeometry(host, input);
  try {
    input.focus();
    input.value = 'Firmware';
    input.setSelectionRange(0, 8, 'backward');
    if (operation === 'composition') input.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
    input.value = value;
    input.setSelectionRange(range[0], range[1], direction);
    const selection = [input.selectionStart, input.selectionEnd, input.selectionDirection];
    const focus = vi.spyOn(input, 'focus');
    const select = vi.spyOn(input, 'setSelectionRange');
    try {
      const event = new InputEvent('input', { bubbles: true, cancelable: true, inputType, isComposing: operation === 'composition' });
      expect(input.dispatchEvent(event)).toBe(true);
      expect(layout.scroll).toHaveBeenCalledExactlyOnceWith({ top: 413, behavior: 'instant' });
      expectSearchEdges(layout.label, 480);
      expectSearchEdges(input, 480);
      expectSearchEdges(layout.submit, 480);
      expect(input.value).toBe(value);
      expect([input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual(selection);
      expect(document.activeElement).toBe(input);
      expect(host.querySelector('input')).toBe(input);
      expect(input.labels?.[0]).toBe(layout.label);
      expect(focus).not.toHaveBeenCalled();
      expect(select).not.toHaveBeenCalled();
      if (operation === 'composition') {
        layout.form.requestSubmit();
        input.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: value }));
      }
      await flush();
      expect(layout.scroll).toHaveBeenCalledTimes(1);
      expect(search).toHaveBeenCalledTimes(1);
      expect(layout.status().getAttribute('aria-live')).toBe('off');
    } finally { focus.mockRestore(); select.mockRestore(); }
  } finally { layout.restore(); }
});

it('keeps a later deliberate scroll and selection when an edited pending search replies after key release', async () => {
  const pending = deferred<ReturnType<typeof page>>();
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockReturnValueOnce(pending.promise);
  const { host, input, button } = mount({ search }); await flush();
  const layout = searchGeometry(host, input);
  try {
    input.focus();
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
    layout.form.requestSubmit();
    expect(search).toHaveBeenCalledTimes(2);
    input.value = 'Firmware'; input.setSelectionRange(8, 8);
    input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText' }));
    expect(layout.scroll).toHaveBeenCalledExactlyOnceWith({ top: 413, behavior: 'instant' });
    input.setSelectionRange(1, 5, 'backward');
    layout.moveByPerson(130);
    const chosenPosition = layout.position();
    input.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
    pending.resolve(page([])); await flush();
    expect(layout.position()).toBe(chosenPosition);
    expect(layout.scroll).toHaveBeenCalledTimes(1);
    expect([input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual([1, 5, 'backward']);
    expect(document.activeElement).toBe(input);
    expect(host.querySelector('li')).toBeNull();
    expect(layout.status().textContent).toBe('Search to read matching verified openings.');
    expect(layout.status().getAttribute('aria-live')).toBe('off');
    button('Back to goal').focus();
    await flush();
    expect(layout.scroll).toHaveBeenCalledTimes(1);
    expect(layout.position()).toBe(chosenPosition);
    expect(document.activeElement).toBe(button('Back to goal'));
    expect(search).toHaveBeenCalledTimes(2);
  } finally { layout.restore(); }
});

it.each(['outside focus', 'hidden form', 'hidden view', 'hidden document', 'inactive document', 'detached form', 'disposed view'] as const)(
  'does not reveal an edited field after %s', async departure => {
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValue(page());
    const { host, input, button, close } = mount({ search }); await flush();
    const layout = searchGeometry(host, input);
    const hidden = vi.spyOn(document, 'hidden', 'get');
    const active = vi.spyOn(document, 'hasFocus');
    try {
      input.focus();
      if (departure === 'outside focus') button('Back to goal').focus();
      if (departure === 'hidden form') layout.form.hidden = true;
      if (departure === 'hidden view') layout.form.parentElement!.hidden = true;
      if (departure === 'hidden document') hidden.mockReturnValue(true);
      if (departure === 'inactive document') active.mockReturnValue(false);
      if (departure === 'detached form') layout.form.remove();
      if (departure === 'disposed view') close();
      const position = layout.position();
      const focus = document.activeElement;
      input.value = 'F'; input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText' }));
      await flush();
      expect(layout.scroll).not.toHaveBeenCalled();
      expect(layout.position()).toBe(position);
      expect(document.activeElement).toBe(focus);
      expect(search).toHaveBeenCalledTimes(1);
    } finally { hidden.mockRestore(); active.mockRestore(); layout.restore(); }
  });

it('reveals the fitted empty correction with the already owned heading and answer', async () => {
  const { host, input } = mount({ search: async ({ terms }) => terms ? page([]) : page() }); await flush();
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
    if (this.matches('.verified-opening-answer')) return new DOMRect(30, 220, 440, 620);
    if (this.id === 'verified-opening-results-heading') return new DOMRect(30, 220, 440, 40);
    if (this.matches('.verified-opening-status')) return new DOMRect(30, 270, 440, 85);
    if (this.matches('.verified-opening-edit-search')) return new DOMRect(30, 820, 200, 20);
    return new DOMRect();
  });
  try {
    input.value = 'unmatched'; input.focus(); input.form!.requestSubmit(); await flush();
    expect(document.activeElement).toBe(host.querySelector('#verified-opening-results-heading'));
    expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 82, behavior: 'instant' });
  } finally { scroll.mockRestore(); bounds.mockRestore(); }
});


it('reveals the exact returned primary row once, while preserving the original qualified name', async () => {
  const long = { ...opening, title: 'Firmware' + 'Engineering'.repeat(12), employer: null };
  const { host, button } = mount({ search: async () => page([long]),
    preview: async () => ({ status: 'available', opening: long, observation: { ...long, text: 'Original posting.' } }) });
  await flush();
  const old = button('Review opening');
  const name = old.getAttribute('aria-label');
  old.click(); await flush();
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
    if (this.matches('.verified-opening-row-primary')) return new DOMRect(30, -100, 440, 350);
    if (this.matches('button[data-reference]')) return new DOMRect(30, 180, 200, 70);
    return new DOMRect();
  });
  try {
    button('Back to search results').click(); await flush();
    const returned = button('Review opening');
    expect(document.activeElement).toBe(returned);
    expect(returned).toBe(old);
    expect(returned.getAttribute('aria-label')).toBe(name);
    const identity = host.querySelector('.verified-opening-row-identity')!;
    expect(identity.querySelector('h3')?.textContent).toBe(long.title);
    expect(identity.textContent).not.toContain('null');
    expect(identity.textContent).toContain(long.identity.postingId);
    expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: -110, behavior: 'instant' });
  } finally { scroll.mockRestore(); bounds.mockRestore(); }
});

it('falls back to the full heading and visible answer when the empty correction group is exceptionally tall', async () => {
  const { host, input } = mount({ search: async ({ terms }) => terms ? page([]) : page() }); await flush();
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
    if (this.matches('.verified-opening-answer')) return new DOMRect(30, 700, 440, 900);
    if (this.id === 'verified-opening-results-heading') return new DOMRect(30, 700, 440, 40);
    if (this.matches('.verified-opening-status')) return new DOMRect(30, 750, 440, 120);
    if (this.matches('.verified-opening-edit-search')) return new DOMRect(30, 1500, 200, 100);
    return new DOMRect();
  });
  try {
    input.value = 'unmatched'; input.focus(); input.form!.requestSubmit(); await flush();
    expect(document.activeElement).toBe(host.querySelector('#verified-opening-results-heading'));
    expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 112, behavior: 'instant' });
  } finally { scroll.mockRestore(); bounds.mockRestore(); }
});


it('does not move the review control during pointer focus before the deliberate click', async () => {
  const { host, button } = mount({}); await flush();
  const review = button('Review opening');
  const primary = host.querySelector<HTMLElement>('.verified-opening-row-primary')!;
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  const groupBounds = vi.spyOn(primary, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, -100, 440, 350));
  const actionBounds = vi.spyOn(review, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, 180, 200, 70));
  try {
    review.dispatchEvent(new Event('pointerdown', { bubbles: true })); review.focus();
    expect(scroll).not.toHaveBeenCalled();
    review.dispatchEvent(new Event('pointerup', { bubbles: true }));
    button('Back to goal').focus(); review.focus();
    expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: -110, behavior: 'instant' });
  } finally { scroll.mockRestore(); groupBounds.mockRestore(); actionBounds.mockRestore(); }
});

it('withdraws the previous review control immediately and refuses a captured detached action', async () => {
  const preview = vi.fn<VerifiedOpeningReader['preview']>().mockResolvedValue({ status: 'held', reason: 'expired' });
  const { host, input, button } = mount({ preview });
  await flush();
  const withdrawn = button('Review opening');
  input.value = 'Firmware'; input.dispatchEvent(new Event('input'));
  expect(host.querySelector('li')).toBeNull();
  expect(withdrawn.isConnected).toBe(false);
  withdrawn.click(); await flush();
  expect(preview).not.toHaveBeenCalled();
  expect(host.querySelector('li')).toBeNull();
});

it('reuses the exact ordered row after a fresh search with a new continuation', async () => {
  const freshCursor = { offset: 20, seal: 'b'.repeat(64) };
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockResolvedValueOnce({ ...page([{ ...opening, identity: { ...opening.identity } }], freshCursor), unavailableSources: ['expired'] })
    .mockResolvedValueOnce(page([]));
  const { host, input, button } = mount({ search });
  await flush();
  const prior = host.querySelector('li');
  const review = button('Review opening');
  input.value = 'Firmware'; input.dispatchEvent(new Event('input'));
  expect(prior?.isConnected).toBe(false);
  input.form!.requestSubmit(); await flush();
  expect(host.querySelector('li')).toBe(prior);
  expect(button('Review opening')).toBe(review);
  expect(host.querySelector('[role=status]')?.textContent).toContain('their verification expired');
  button('Next page of verified openings').click(); await flush();
  expect(search).toHaveBeenLastCalledWith({ terms: 'Firmware', continuation: freshCursor });
});

it('keeps construction of a changed page detached and bounded before another task', async () => {
  const rows = Array.from({ length: 20 }, (_, i) => ({ ...opening, reference: String(i).padStart(64, '0') }));
  const pending = deferred<ReturnType<typeof page>>();
  const { host } = mount({ search: () => pending.promise });
  const create = vi.spyOn(document, 'createElement');
  try {
    pending.resolve(page(rows)); await flush();
    expect(create.mock.calls.filter(([tag]) => tag === 'li').length).toBeLessThanOrEqual(4);
    expect(host.querySelectorAll('li')).toHaveLength(0);
    expect(host.querySelector('[role=status]')?.textContent).toContain('Reading verified openings');
  } finally { create.mockRestore(); }
});

it.each([
  ['reference', { reference: '8'.repeat(64) }],
  ['response digest', { responseSha256: 'd'.repeat(64) }],
  ['content digest', { contentSha256: 'd'.repeat(64) }],
  ['text digest', { textSha256: 'd'.repeat(64) }],
  ['source URL', { sourceUrl: 'https://example.test/jobs/other' }],
  ['API URL', { apiUrl: 'https://example.test/api/jobs/other' }],
  ['origin label', { originGoalLabel: 'A different goal' }],
  ['missing employer', { employer: null }],
  ['identity', { identity: { ...opening.identity, postingId: 'different' } }],
  ['verification ID', { verificationId: '4c398cdf-166c-400f-adce-fef4684926ac' }],
  ['observation time', { observedAt: opening.observedAt + 1 }],
  ['title', { title: 'Different title' }],
] as const)('rebuilds rather than retaining a changed %s and binds only the fresh control', async (_, changed) => {
  const replacement = { ...opening, ...changed };
  const preview = vi.fn<VerifiedOpeningReader['preview']>().mockResolvedValue({ status: 'held', reason: 'expired' });
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockResolvedValueOnce(page([replacement]));
  const { host, input, button } = mount({ search, preview }); await flush();
  const old = button('Review opening');
  input.value = 'new terms'; input.dispatchEvent(new Event('input'));
  input.form!.requestSubmit(); await flush();
  const current = button('Review opening');
  expect(current).not.toBe(old);
  expect(old.isConnected).toBe(false);
  old.click(); await flush();
  expect(preview).not.toHaveBeenCalled();
  expect(host.querySelector('li h3')?.textContent).toBe(replacement.title);
  current.click(); await flush();
  expect(preview).toHaveBeenCalledExactlyOnceWith({ reference: replacement.reference });
});

it('rebuilds the whole projection when the ordered references change', async () => {
  const other = { ...opening, reference: '8'.repeat(64), title: 'Other opening' };
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening, other]))
    .mockResolvedValueOnce(page([other, opening]));
  const { host, input } = mount({ search }); await flush();
  const previous = Array.from(host.querySelectorAll('li'));
  input.form!.requestSubmit(); await flush();
  const current = Array.from(host.querySelectorAll('li'));
  expect(current.map(row => row.querySelector('h3')?.textContent)).toEqual([other.title, opening.title]);
  expect(current.every(row => !previous.includes(row))).toBe(true);
});

it('builds twenty rows in five bounded tasks and publishes the complete page in one mutation', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const rows = Array.from({ length: 20 }, (_, i) => ({ ...opening, reference: String(i).padStart(64, '0') }));
  const pending = deferred<ReturnType<typeof page>>();
  const { host } = mount({ search: () => pending.promise });
  const create = vi.spyOn(document, 'createElement');
  const list = host.querySelector('ul')!;
  const changes = vi.fn();
  const observer = new MutationObserver(changes);
  observer.observe(list, { childList: true });
  try {
    pending.resolve(page(rows)); await flush();
    for (let turn = 1; turn <= 4; turn++) {
      expect(create.mock.calls.filter(([tag]) => tag === 'li')).toHaveLength(turn * 4);
      expect(list.children).toHaveLength(0);
      expect(changes).not.toHaveBeenCalled();
      await vi.advanceTimersToNextTimerAsync();
    }
    await flush();
    expect(create.mock.calls.filter(([tag]) => tag === 'li')).toHaveLength(20);
    expect(list.children).toHaveLength(20);
    expect(changes).toHaveBeenCalledTimes(1);
    expect((changes.mock.calls[0][0] as MutationRecord[])[0].addedNodes).toHaveLength(20);
    expect(host.querySelector('[role=status]')?.textContent).toContain('Showing 20 openings');
  } finally { observer.disconnect(); create.mockRestore(); vi.useRealTimers(); }
});

it('replaces an initial page still being prepared when the person immediately searches', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  try {
    const search = vi.fn<VerifiedOpeningReader['search']>()
      .mockResolvedValueOnce(page(Array.from({ length: 20 }, () => opening), cursor))
      .mockResolvedValueOnce(page([{ ...opening, title: 'New exact result' }]));
    const { host, input } = mount({ search });
    await flush();
    await vi.advanceTimersToNextTimerAsync();
    expect(host.querySelectorAll('li')).toHaveLength(0);
    expect(host.querySelector('[role=status]')?.textContent).toBe('Reading verified openings…');
    input.focus();
    input.value = 'Firmware';
    input.form!.requestSubmit();
    await flush();
    await vi.runAllTimersAsync();
    expect(search).toHaveBeenCalledTimes(2);
    expect(search).toHaveBeenLastCalledWith({ terms: 'Firmware', continuation: null });
    expect(host.querySelectorAll('li')).toHaveLength(1);
    expect(host.querySelector('li h3')?.textContent).toBe('New exact result');
    expect(document.activeElement).toBe(host.querySelector('#verified-opening-results-heading'));
    expect(host.querySelector('[role=status]')?.textContent).not.toContain('20 openings');
    expect(host.querySelector<HTMLButtonElement>('.verified-opening-results > button')!.hidden).toBe(true);
  } finally { vi.useRealTimers(); }
});

it.each(['edit', 'new search', 'dispose', 'withdrawal'] as const)('withdraws bounded preparation after %s without stale paint', async reason => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const rows = Array.from({ length: 20 }, (_, i) => ({ ...opening, reference: String(i).padStart(64, '0') }));
  let reject!: () => void;
  const old = new Promise<ReturnType<typeof page>>((_, fail) => { reject = () => fail(new VerifiedOpeningEntryUnavailable()); });
  const search = vi.fn<VerifiedOpeningReader['search']>().mockReturnValueOnce(old).mockResolvedValueOnce(page(rows))
    .mockResolvedValueOnce(page([{ ...opening, title: 'Current replacement' }]));
  const { host, input, close } = mount({ search });
  try {
    input.form!.requestSubmit(); await flush();
    await vi.advanceTimersToNextTimerAsync();
    expect(host.querySelectorAll('li')).toHaveLength(0);
    if (reason === 'dispose') close();
    else if (reason === 'withdrawal') reject();
    else {
      input.value = 'new term'; input.dispatchEvent(new Event('input'));
      if (reason === 'new search') input.form!.requestSubmit();
    }
    await vi.runAllTimersAsync(); await flush();
    if (reason === 'new search') expect(host.querySelector('li h3')?.textContent).toBe('Current replacement');
    else expect(host.querySelectorAll('li')).toHaveLength(0);
    expect(host.textContent).not.toContain('Showing 20 openings');
    if (reason === 'withdrawal') expect(host.textContent).toContain('current applicant could not be confirmed');
  } finally { vi.useRealTimers(); }
});

it.each(['row focus', 'wheel movement'] as const)('keeps the previous continuation after later %s during preparation', async activity => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const rows = Array.from({ length: 20 }, (_, i) => ({ ...opening, reference: String(i).padStart(64, '0') }));
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockResolvedValueOnce(page(rows)).mockResolvedValueOnce(page([]));
  const { host, button } = mount({ search }); await flush();
  try {
    const old = button('Review opening');
    const next = button('Next page of verified openings');
    next.focus(); next.click(); await flush();
    await vi.advanceTimersToNextTimerAsync();
    if (activity === 'row focus') old.focus(); else window.dispatchEvent(new Event('wheel'));
    await vi.runAllTimersAsync(); await flush();
    expect(button('Review opening')).toBe(old);
    expect(document.activeElement).toBe(activity === 'row focus' ? old : next);
    expect(host.querySelector('[role=status]')?.textContent).toContain('Current page retained');
    next.focus(); next.click(); await flush();
    expect(search).toHaveBeenLastCalledWith({ terms: '', continuation: cursor });
  } finally { vi.useRealTimers(); }
});

it('keeps focus and selection from the last preparation turn without a second arrival', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const rows = Array.from({ length: 20 }, (_, i) => ({ ...opening, reference: String(i).padStart(64, '0') }));
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockResolvedValueOnce(page(rows));
  const { host, input } = mount({ search }); await flush();
  const create = vi.spyOn(document, 'createElement');
  try {
    input.value = 'Firmware'; input.focus(); input.dispatchEvent(new Event('input'));
    input.form!.requestSubmit(); await flush();
    const built = () => create.mock.calls.filter(([tag]) => tag === 'li').length;
    for (let turn = 0; turn < 10 && built() < 16; turn++) await vi.advanceTimersToNextTimerAsync();
    expect(built()).toBe(16);
    input.setSelectionRange(1, 4);
    await vi.runAllTimersAsync(); await flush();
    expect(host.querySelectorAll('li')).toHaveLength(20);
    expect(document.activeElement).toBe(input);
    expect([input.selectionStart, input.selectionEnd]).toEqual([1, 4]);
    expect(host.querySelector('[role=status]')?.getAttribute('aria-live')).toBe('polite');
    expect(host.querySelector('#verified-opening-results-heading')?.hasAttribute('aria-describedby')).toBe(false);
  } finally { create.mockRestore(); vi.useRealTimers(); }
});

it('does not requalify a previously detached page after a failed fresh search', async () => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page()).mockRejectedValueOnce('read failed')
    .mockResolvedValueOnce(page());
  const { host, input, button } = mount({ search }); await flush();
  const old = button('Review opening');
  input.value = 'other'; input.dispatchEvent(new Event('input'));
  input.form!.requestSubmit(); await flush();
  expect(host.querySelector('li')).toBeNull();
  input.form!.requestSubmit(); await flush();
  expect(button('Review opening')).not.toBe(old);
});

it('names the lost exact selection when Back returns a replacement with the same title', async () => {
  const replacement = { ...opening, reference: '8'.repeat(64) };
  const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(page([opening], cursor))
    .mockResolvedValueOnce(page([replacement]));
  const preview = vi.fn<VerifiedOpeningReader['preview']>().mockResolvedValue({ status: 'held', reason: 'expired' });
  const { host, button } = mount({ search, preview }); await flush();
  const old = button('Review opening'); old.click(); await flush();
  const back = button('Back to search results'); back.click(); await flush();
  expect(search).toHaveBeenLastCalledWith({ terms: '', continuation: null });
  expect(document.activeElement).toBe(host.querySelector('#verified-opening-results-heading'));
  expect(host.querySelector('li h3')?.textContent).toBe(opening.title);
  expect(host.querySelector('[role=status]')?.textContent).toContain('Your selected opening is no longer available on this page');
  expect(button('Review opening')).not.toBe(old);
  old.click(); back.click(); await flush();
  expect(preview).toHaveBeenCalledTimes(1);
  expect(search).toHaveBeenCalledTimes(2);
});


it('separates employer confirmation from eligible counts on the first and next page', async () => {
  const review = vi.fn();
  const search = vi.fn<VerifiedOpeningReader['search']>()
    .mockResolvedValueOnce({ ...page([opening], cursor), unavailableSources: ['employer_unconfirmed'] })
    .mockResolvedValueOnce({ ...page([]), unavailableSources: ['employer_unconfirmed', 'expired'] });
  const { host, input, button } = mount({ search }, 'Back to goal', undefined, { terms: 'Firmware', reviewCompanies: review });
  await flush();
  expect(search).toHaveBeenNthCalledWith(1, { terms: 'Firmware', continuation: null });
  expect(host.querySelector('[role=status]')?.textContent).toContain('Showing 1 opening, number 1.');
  expect(host.querySelector('[role=status]')?.textContent).toContain('Some matching employers need confirmation.');
  const earlierReview = button('Review followed companies');
  button('Next page of verified openings').click();
  await flush();
  expect(search).toHaveBeenNthCalledWith(2, { terms: 'Firmware', continuation: cursor });
  expect(host.querySelector('[role=status]')?.textContent).toContain('Some matching employers need confirmation.');
  expect(host.querySelector('[role=status]')?.textContent).toContain('their verification expired');
  expect(host.querySelector('[role=status]')?.textContent).not.toContain('No verified openings match');
  expect(host.querySelector('li')).toBeNull();
  expect(button('Edit search')).toBeUndefined();
  earlierReview.click();
  expect(review).not.toHaveBeenCalled();
  const currentReview = button('Review followed companies');
  currentReview.click();
  expect(review.mock.calls).toEqual([['Firmware']]);
  input.value = 'Changed';
  input.dispatchEvent(new Event('input'));
  currentReview.click();
  expect(review).toHaveBeenCalledTimes(1);
});

it('leaves Agent navigation intact while explaining where to confirm the employer', async () => {
  const { host, button } = mount({ search: async () => ({ ...page([]), unavailableSources: ['employer_unconfirmed'] }) }, 'Back to agent session');
  await flush();
  expect(host.querySelector('[role=status]')?.textContent).toContain('Followed companies from your saved goal');
  expect(button('Review followed companies')).toBeUndefined();
  expect(button('Back to agent session')).toBeTruthy();
});

it('presents the unconfirmed exact preview as held and permits only its original citation and company review', async () => {
  const review = vi.fn();
  const facts = vi.fn();
  const personalAssessment = {
    historyPage: vi.fn(), check: vi.fn(), facts, review: vi.fn(), retire: vi.fn(), assess: vi.fn(),
  };
  const observation = { ...opening, text: 'Retained exact posting text.' };
  const preview = vi.fn<VerifiedOpeningReader['preview']>()
    .mockResolvedValueOnce({ status: 'held', reason: 'employer_unconfirmed', citation: observation })
    .mockResolvedValueOnce({ status: 'available', opening, observation });
  const { host, button } = mount({ preview, personalAssessment }, 'Back to goal', undefined, { reviewCompanies: review });
  await flush();
  button('Review opening').click();
  await flush();
  expect(host.querySelector('blockquote')?.textContent).toBe(observation.text);
  expect(host.textContent).toContain('This opening’s employer could not be confirmed.');
  expect(host.querySelector('section[aria-label^="Assessment for"]')).toBeNull();
  expect(facts).not.toHaveBeenCalled();
  const heldReview = button('Review followed companies');
  heldReview.click();
  expect(review.mock.calls).toEqual([['']]);
  button('Back to search results').click();
  await flush();
  heldReview.click();
  expect(review).toHaveBeenCalledTimes(1);
  button('Review opening').click();
  await flush();
  expect(host.textContent).toContain('Original verification available.');
  expect(button('Review followed companies')).toBeUndefined();
});

it.each(['posting_changed', 'posting_closed'] as const)('accepts an opening which a later check withheld as %s', async withheld => {
  const child: SavedGoalFeatureEntry<'verified_openings'> = { feature: 'verified_openings',
    useCurrent: work => work('child'), returnToParent: () => undefined, close: () => {} };
  const call = vi.fn().mockResolvedValueOnce({ ...page([]), unavailableSources: [withheld] })
    .mockResolvedValueOnce({ status: 'held', reason: withheld });
  const reader = nativeVerifiedOpenings(child, call)!;
  await expect(reader.search({ terms: '', continuation: null })).resolves.toMatchObject({ unavailableSources: [withheld] });
  await expect(reader.preview({ reference: opening.reference })).resolves.toEqual({ status: 'held', reason: withheld });
});

it('recognizes the protected hold at the native boundary without accepting an attached eligible result', async () => {
  const child: SavedGoalFeatureEntry<'verified_openings'> = { feature: 'verified_openings',
    useCurrent: work => work('child'), returnToParent: () => undefined, close: () => {} };
  const held = { status: 'held', reason: 'employer_unconfirmed', citation: { ...opening, text: 'Exact source.' } };
  const call = vi.fn().mockResolvedValueOnce({ ...page([]), unavailableSources: ['employer_unconfirmed'] })
    .mockResolvedValueOnce(held).mockResolvedValueOnce({ ...held, opening });
  const reader = nativeVerifiedOpenings(child, call)!;
  await expect(reader.search({ terms: '', continuation: null })).resolves.toMatchObject({ unavailableSources: ['employer_unconfirmed'] });
  await expect(reader.preview({ reference: opening.reference })).resolves.toEqual(held);
  await expect(reader.preview({ reference: opening.reference })).rejects.toThrow('unavailable');
});
