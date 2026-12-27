import { invoke } from '@tauri-apps/api/core';
import type { Invoke } from './local-goals';
import { isSourceDefinition, sourceFields, type SourceDefinition, type SourceInput } from './native-vacancy-source-trial';

export type SavedSource = { id: string; mode: SourceInput['mode']; definition: SourceDefinition; role: string };
export type SourceLibraryInput =
  | { operation: 'list' }
  | { operation: 'save'; trial: SourceInput; expected: SourceDefinition; role: string }
  | { operation: 'open' | 'remove'; entry: SavedSource };
type LibraryFailure = 'invalid' | 'unavailable' | 'stale' | 'full' | 'unconfirmed';
export type SourceLibraryResult =
  | { state: 'listed'; entries: SavedSource[] }
  | { state: 'saved'; entry: SavedSource; created: boolean }
  | { state: 'opened'; entry: SavedSource }
  | { state: 'removed'; id: string }
  | { state: LibraryFailure };

function exact(value: unknown, ...keys: string[]): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

export function validRole(value: unknown): value is string {
  return typeof value === 'string' && value.length <= 160 && value.trim() === value &&
    !/[\p{Cc}\p{Cs}]/u.test(value) && Array.from(value).length <= 80;
}

function validDefinition(value: unknown): value is SourceDefinition {
  return isSourceDefinition(value) && [value.name, value.platform, value.publisher].every(validRole);
}

function savedEntry(value: unknown): value is SavedSource {
  if (!exact(value, 'id', 'mode', 'definition', 'role') || !validRole(value.role) ||
      typeof value.id !== 'string' || !/^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/.test(value.id) ||
      value.id === '00000000-0000-0000-0000-000000000000' || !validDefinition(value.definition)) return false;
  const { name, platform, version, publisher } = value.definition;
  return value.mode === 'supplied' ||
    (value.mode === 'create' && name === platform && version === 1 && publisher === 'Kareero');
}

// The order of object keys in a transport reply has no bearing on the source identity.
function rulesKey({ mode, definition, role }: Omit<SavedSource, 'id'>) {
  return JSON.stringify([mode, role, definition.name, definition.publisher, definition.platform,
    definition.version, ...sourceFields.map(field => definition.fields[field])]);
}

function validRequest(input: SourceLibraryInput) {
  if (input.operation === 'list') return exact(input, 'operation');
  if (input.operation === 'open' || input.operation === 'remove') {
    return exact(input, 'operation', 'entry') && savedEntry(input.entry);
  }
  if (input.operation !== 'save' || !exact(input, 'operation', 'trial', 'expected', 'role') ||
      !validRole(input.role) || !validDefinition(input.expected)) return false;
  const { trial } = input;
  const bytes = new TextEncoder();
  if (typeof trial?.pages !== 'string' || trial.pages.length > 65_536 || bytes.encode(trial.pages).length > 65_536) return false;
  if (trial.mode === 'create') {
    return exact(trial, 'mode', 'pages', 'name') && trial.name === input.expected.name && validRole(trial.name);
  }
  return trial.mode === 'supplied' && exact(trial, 'mode', 'pages', 'definition') &&
    typeof trial.definition === 'string' && trial.definition.length <= 4096 && bytes.encode(trial.definition).length <= 4096;
}

function confirmed(input: SourceLibraryInput, answer: unknown): SourceLibraryResult | undefined {
  if (exact(answer, 'state')) {
    if (answer.state === 'invalid' || answer.state === 'unavailable' || answer.state === 'stale' ||
        answer.state === 'full' || answer.state === 'unconfirmed') return { state: answer.state };
    return;
  }
  switch (input.operation) {
    case 'list': {
      if (!exact(answer, 'state', 'entries') || answer.state !== 'listed' ||
          !Array.isArray(answer.entries) || answer.entries.length > 100) return;
      const entries: SavedSource[] = [];
      const ids = new Set<string>();
      const identities = new Set<string>();
      for (const entry of answer.entries) {
        if (!savedEntry(entry) || ids.has(entry.id) || identities.has(rulesKey(entry))) return;
        ids.add(entry.id);
        identities.add(rulesKey(entry));
        entries.push(entry);
      }
      return { state: 'listed', entries };
    }
    case 'save': {
      if (!exact(answer, 'state', 'entry', 'created') || answer.state !== 'saved' ||
          typeof answer.created !== 'boolean' || !savedEntry(answer.entry) ||
          rulesKey(answer.entry) !== rulesKey({ mode: input.trial.mode, definition: input.expected, role: input.role })) return;
      return { state: 'saved', entry: answer.entry, created: answer.created };
    }
    case 'open':
      if (exact(answer, 'state', 'entry') && answer.state === 'opened' && savedEntry(answer.entry) &&
          answer.entry.id === input.entry.id && rulesKey(answer.entry) === rulesKey(input.entry)) {
        return { state: 'opened', entry: answer.entry };
      }
      return;
    case 'remove':
      if (exact(answer, 'state', 'id') && answer.state === 'removed' && answer.id === input.entry.id) {
        return { state: 'removed', id: input.entry.id };
      }
  }
}

export function createSavedSourceLibrary(call: Invoke = invoke) {
  return async (input: SourceLibraryInput): Promise<SourceLibraryResult> => {
    if (!validRequest(input)) return { state: 'invalid' };
    const failure: SourceLibraryResult = {
      state: input.operation === 'remove' || input.operation === 'save' ? 'unconfirmed' : 'unavailable',
    };
    let release: (() => void) | undefined;
    try {
      const timeout = new Promise<undefined>(done => {
        const timer = setTimeout(() => done(undefined), 15_000);
        release = () => clearTimeout(timer);
      });
      const reply = await Promise.race([call('visit_saved_vacancy_sources', { input }), timeout]);
      return confirmed(input, reply) ?? failure;
    } catch {
      return failure;
    } finally {
      release?.();
    }
  };
}
