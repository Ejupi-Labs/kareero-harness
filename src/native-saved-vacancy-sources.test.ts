import { describe, expect, it, vi } from 'vitest';
import { createSavedSourceLibrary, type SavedSource, type SourceLibraryInput } from './native-saved-vacancy-sources';
import type { Invoke } from './local-goals';

const entry: SavedSource = {
  id: '25815481-e5f5-4efe-a911-15c7f648e594', mode: 'create', role: 'Electrical technician',
  definition: {
    schema: 1, name: 'Trade openings', platform: 'Trade openings', publisher: 'Kareero',
    version: 1, capability: 'preview_examples',
    fields: { id: 'jobKey', title: 'title', employer: 'organization', location: 'location', status: 'state' },
  },
};
const save: SourceLibraryInput = {
  operation: 'save', role: entry.role, expected: entry.definition,
  trial: { mode: 'create', name: entry.definition.name, pages: JSON.stringify({ pages: [{ state: 'complete', items: [{ jobKey: 'AX', title: 'Technician', organization: 'Example', location: 'Bern', state: 'open' }] }] }) },
};
const reply = (result: unknown) => createSavedSourceLibrary(async () => result);

describe('ordinary vacancy source library replies', () => {
  it('rejects a saved identity with a different UUID version or variant', async () => {
    for (const id of ['25815481-e5f5-1efe-a911-15c7f648e594', '25815481-e5f5-4efe-f911-15c7f648e594']) {
      const bad = { ...entry, id };
      expect(await reply({ state: 'listed', entries: [bad] })({ operation: 'list' })).toEqual({ state: 'unavailable' });
      const invoke = vi.fn<Invoke>();
      expect(await createSavedSourceLibrary(invoke)({ operation: 'remove', entry: bad })).toEqual({ state: 'invalid' });
      expect(invoke).not.toHaveBeenCalled();
    }
  });

  it('retains mode, identity and roles without trusting key order', async () => {
    const fields = Object.fromEntries(Object.entries(entry.definition.fields).reverse());
    const echoed = { ...entry, definition: { ...entry.definition, fields } };
    expect(await reply({ state: 'saved', entry: echoed, created: false })(save)).toEqual({ state: 'saved', entry, created: false });
    expect(await reply({ state: 'opened', entry: echoed })({ operation: 'open', entry })).toEqual({ state: 'opened', entry });
    expect(await reply({ state: 'removed', id: entry.id })({ operation: 'remove', entry })).toEqual({ state: 'removed', id: entry.id });
  });

  it('rejects duplicate identities and invalid records throughout a list', async () => {
    for (const entries of [[entry, entry], [entry, { ...entry, role: '' }],
      [entry, { ...entry, id: '25815481-e5f5-4efe-a911-15c7f648e593' }],
      [{ ...entry, role: ' role' }], [{ ...entry, role: 'x'.repeat(81) }],
      [{ ...entry, mode: 'remote' }], [{ ...entry, pages: {} }],
      [{ ...entry, definition: { ...entry.definition, publisher: 'Unconfirmed' } }],
      [{ ...entry, definition: { ...entry.definition, fields: { ...entry.definition.fields, title: 'state' } } }],
      [{ ...entry, definition: { ...entry.definition, version: 2 } }],
      Array.from({ length: 101 }, (_, i) => ({ ...entry, role: String(i), id: entry.id.slice(0, -3) + String(i).padStart(3, '0') }))]) {
      expect(await reply({ state: 'listed', entries })({ operation: 'list' })).toEqual({ state: 'unavailable' });
    }
  });

  it('does not present a different definition, mode, role or receipt as mine', async () => {
    for (const other of [{ ...entry, role: 'A different job' }, { ...entry, mode: 'supplied' },
      { ...entry, definition: { ...entry.definition, fields: { ...entry.definition.fields, status: 'status' } } }]) {
      expect(await reply({ state: 'opened', entry: other })({ operation: 'open', entry })).toEqual({ state: 'unavailable' });
      expect(await reply({ state: 'saved', entry: other, created: true })(save)).toEqual({ state: 'unconfirmed' });
    }
    const changed = { ...entry, id: '25815481-e5f5-4efe-a911-15c7f648e593' };
    expect(await reply({ state: 'opened', entry: changed })({ operation: 'open', entry })).toEqual({ state: 'unavailable' });
    expect(await reply({ state: 'removed', id: changed.id })({ operation: 'remove', entry })).toEqual({ state: 'unconfirmed' });
    expect(await reply({ state: 'invalid', record: entry })(save)).toEqual({ state: 'unconfirmed' });
    expect(await reply({ state: 'stale' })({ operation: 'remove', entry })).toEqual({ state: 'stale' });
  });

  it('does not forward local paths, mismatched labels or an oversized submission', async () => {
    const call = vi.fn<Invoke>();
    const visit = createSavedSourceLibrary(call);
    for (const bad of [{ ...save, path: 'example' }, { ...save, role: '\n' },
      { ...save, trial: { ...save.trial, pages: 'ü'.repeat(32769) } },
      { ...save, trial: { ...save.trial, name: 'another tool' } },
      { ...save, trial: { ...save.trial, response: entry } }]) {
      expect(await visit(bad)).toEqual({ state: 'invalid' });
    }
    expect(call).not.toHaveBeenCalled();
  });

  it('uses a single bounded request for an unresolved write', async () => {
    vi.useFakeTimers();
    try {
      const call = vi.fn<Invoke>().mockImplementation(() => new Promise<unknown>(() => {}));
      const waiting = createSavedSourceLibrary(call)(save);
      await vi.advanceTimersByTimeAsync(15_000);
      expect(await waiting).toEqual({ state: 'unconfirmed' });
      expect(call).toHaveBeenCalledExactlyOnceWith('visit_saved_vacancy_sources', { input: save });
    } finally { vi.useRealTimers(); }
  });
});
