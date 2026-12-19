// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountVerifiedOpenings, type VerifiedOpening, type VerifiedOpeningReader } from './verified-openings';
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
function mount(reader?: Partial<VerifiedOpeningReader>) {
  const host = document.createElement('main');
  document.body.append(host);
  const target = mountVerifiedOpenings(host, goal, reader && {
    search: async () => page(), preview: async () => { throw new Error('Unscheduled preview'); }, ...reader,
  }, 'Back to goal', () => {});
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

it('distinguishes an unavailable local read from an empty search and keeps retry possible', async () => {
  const search = vi.fn<VerifiedOpeningReader['search']>().mockRejectedValueOnce(new Error('unavailable')).mockResolvedValueOnce(page([]));
  const { host, input, button } = mount({ search });
  await flush();
  expect(host.querySelector('[role=status]')?.textContent).toContain('could not be read');
  expect(input.form?.hidden).toBe(false);
  expect(input.type).toBe('text');
  expect(input.labels?.[0]?.textContent).toBe('Title or employer');
  expect(host.querySelector('[role=region][aria-labelledby]')).not.toBeNull();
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
  expect(status).toContain('original verification has expired');
  expect(status).toContain('latest source check was inconclusive');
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
