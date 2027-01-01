import { expect, it, vi } from 'vitest';
import { createOpenApplicationNative, validIntroduction } from './open-application-native';
import type { SavedGoalFeatureEntry } from './retained-search-entry';
import type { Invoke } from './local-goals';

const id = (n: number) => '87654321-4321-4321-8321-' + String(n).padStart(12, '0');
const child = {
  feature: 'followed_companies', useCurrent: work => work(id(1)),
  returnToParent: () => undefined, close() {},
} satisfies SavedGoalFeatureEntry<'followed_companies'>;

it('uses exact UTF-8 bytes and only allows LF among controls in a literal introduction', () => {
  expect(validIntroduction('  Rail <literal>\n  ')).toBe(true);
  expect(validIntroduction('é'.repeat(2048))).toBe(true);
  for (const text of ['é'.repeat(2049), '   \n', 'x\tx', 'x\rx', 'x\u202ex', 'x\u2066x', 'x\ud800x', 'x\u2028x', 'x\u2029x', '\u200b\u00ad']) {
    expect(validIntroduction(text)).toBe(false);
  }
});

it('rejects malformed or duplicate document choices and malformed Save replies', async () => {
  const document = { fileVersionId: id(4), filename: 'CV.docx', format: 'docx', contentDigest: 'f'.repeat(64) };
  const ready = { status: 'ready', requestId: id(3), head: 0, documents: [document] };
  const invoke = vi.fn<Invoke>();
  const native = createOpenApplicationNative(child, invoke);
  for (const invalid of [{ ...ready, evidence: id(2) }, { ...ready, documents: [document, document] },
    { ...ready, documents: [{ ...document, filename: 'é'.repeat(128) }] }, { ...ready, documents: [] },
    { ...ready, documents: [{ ...document, path: '/private-file' }] }]) {
    invoke.mockResolvedValue(invalid);
    expect(await native.prepare(id(2), () => true)).toEqual({ status: 'unavailable' });
  }
  invoke.mockResolvedValue({ status: 'saved', revision: 1, savedAt: 1, path: '/private' });
  expect(await native.save(id(2), { requestId: id(3), fileVersionId: id(4), introduction: 'Hello' }, () => true))
    .toEqual({ status: 'unconfirmed' });
  const intent = { requestId: id(3), fileVersionId: id(4), introduction: 'Hello' };
  for (const status of ['not_saved', 'watch_limit']) {
    invoke.mockResolvedValue({ status });
    expect(await native.save(id(2), intent, () => true)).toEqual({ status });
  }
  invoke.mockResolvedValue({ status: 'watch_limit' });
  expect(await native.prepare(id(2), () => true)).toEqual({ status: 'watch_limit' });
  invoke.mockResolvedValue({ status: 'watch_limit', path: '/private' });
  expect(await native.save(id(2), intent, () => true)).toEqual({ status: 'unconfirmed' });
  invoke.mockClear();
  expect(await native.check(id(2), { requestId: id(3), fileVersionId: id(4), introduction: 'Hi\tthere' }, () => true))
    .toEqual({ status: 'unconfirmed' });
  expect(invoke).not.toHaveBeenCalled();
});

it('keeps bounded historical revisions in descending cursor order without a write', async () => {
  const source = {
    name: 'Alder', officialDomain: 'alder.example', qualifier: 'Rail', publisher: 'Alder',
    sourceUrl: 'https://alder.example/jobs', finalUrl: 'https://alder.example/jobs',
    observedAt: 1, publisherDate: null, excerpt: 'Open applications welcome.',
    channel: { destination: 'rail@alder.example', scope: 'Rail', instructions: 'Tell us about your interest.',
      excerpt: 'Open applications welcome.' },
  };
  const draft = (revision: number) => ({
    revision, savedAt: 2, introduction: 'Exact invitation response.\n',
    document: { fileVersionId: id(4), filename: 'CV.docx', format: 'docx', contentDigest: 'f'.repeat(64) }, source,
  });
  const first = { status: 'history', drafts: [9, 8, 7, 6, 5].map(draft), more: 5 };
  const last = { status: 'history', drafts: [4, 3, 2, 1].map(draft), more: null };
  const invoke = vi.fn<Invoke>().mockResolvedValueOnce(first).mockResolvedValueOnce(last);
  const native = createOpenApplicationNative(child, invoke);
  expect(await native.history(id(2), null, () => true)).toEqual(first);
  expect(await native.history(id(2), 5, () => true)).toEqual(last);
  for (const invalid of [{ ...last, drafts: [5, 4].map(draft) }, { ...last, drafts: [4, 4].map(draft) },
    { ...last, more: 2 }, { ...last, drafts: [{ ...draft(4), source: { ...source, channel: null } }] }]) {
    invoke.mockResolvedValueOnce(invalid);
    expect(await native.history(id(2), 5, () => true)).toEqual({ status: 'unavailable' });
  }
  expect(invoke.mock.calls.map(([, args]) => (args?.request as { operation: string }).operation))
    .toEqual(Array(6).fill('history'));
});

it('treats a save which never got its turn as not saved and claims nothing for its check', async () => {
  const invoke = vi.fn<Invoke>().mockRejectedValue('busy');
  const native = createOpenApplicationNative(child, invoke);
  const intent = { requestId: id(3), fileVersionId: id(4), introduction: 'Hello' };
  expect(await native.prepare(id(2), () => true)).toEqual({ status: 'busy' });
  expect(await native.save(id(2), intent, () => true)).toEqual({ status: 'not_saved' });
  expect(await native.check(id(2), intent, () => true)).toEqual({ status: 'unconfirmed' });
});
