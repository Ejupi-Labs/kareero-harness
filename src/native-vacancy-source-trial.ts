import { invoke } from '@tauri-apps/api/core';
import type { Invoke } from './local-goals';

export const sourceFields = ['id', 'title', 'employer', 'location', 'status'] as const;
export type SourceField = typeof sourceFields[number];
export type SourceInput = { mode: 'supplied'; definition: string; pages: string }
  | { mode: 'create'; name: string; pages: string };
export type SourceTarget = 'definition' | 'name' | 'pages';
const reasons = [
  'invalid_json', 'duplicate_key', 'definition_too_large', 'definition_shape', 'definition_missing_field',
  'definition_extra_field', 'definition_value', 'unsupported_schema', 'unsupported_capability', 'mapping_shape',
  'mapping_value', 'repeated_mapping', 'source_name', 'pages_too_large', 'pages_shape', 'page_count', 'page_shape',
  'page_state', 'item_count', 'page_unavailable', 'unavailable_items', 'terminal_tail', 'more_pages', 'example_needed',
  'item_shape', 'item_missing_field', 'item_extra_field', 'item_value', 'missing_alias', 'ambiguous_field',
] as const;

export type SourceDiagnostic = {
  target: SourceTarget;
  reason: typeof reasons[number];
  field?: SourceField | 'schema' | 'name' | 'publisher' | 'platform' | 'version' | 'capability' | 'fields' | 'state' | 'items';
  page?: number;
  item?: number;
};
export type SourceDefinition = {
  schema: 1;
  name: string;
  publisher: string;
  platform: string;
  version: number;
  capability: 'preview_examples';
  fields: Record<SourceField, string>;
};
type Position = { page: number; item: number };
export type SourceObservation = { title: string; employer: string; location: string; status: 'open' | 'closed'; positions: Position[] };
type SourceOpening = { id: string; observations: SourceObservation[] };
type Counts = { checkedPages: number; openings: number; repeats: number; conflicts: number; closed: number };
export type SourceResult = { mode: SourceInput['mode'] } & (
  { state: 'invalid'; diagnostic: SourceDiagnostic } | {
    state: 'preview'; definition?: SourceDefinition; generatedDefinition?: string;
    coverage: 'complete' | 'partial' | 'unavailable'; counts: Counts; openings: SourceOpening[]; diagnostic?: SourceDiagnostic;
  }
);

function shape(value: unknown, required: readonly string[], optional: readonly string[] = []): value is Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  return required.every(key => Object.hasOwn(value, key)) && Object.keys(value).every(key => required.includes(key) || optional.includes(key));
}
const allowed = (value: unknown, list: readonly string[]) => typeof value === 'string' && list.includes(value);
const number = (value: unknown, min: number, max: number) => typeof value === 'number' && Number.isInteger(value) && value >= min && value <= max;
const text = (value: unknown, max: number) => typeof value === 'string' && value.length > 0 && value.length <= max * 2;

function diagnostic(value: unknown, mode: SourceInput['mode']) {
  return shape(value, ['target', 'reason'], ['field', 'page', 'item']) &&
    allowed(value.target, ['pages', mode === 'supplied' ? 'definition' : 'name']) && allowed(value.reason, reasons) &&
    (value.field === undefined || allowed(value.field, [...sourceFields, 'schema', 'name', 'publisher', 'platform', 'version', 'capability', 'fields', 'state', 'items'])) &&
    (value.page === undefined || number(value.page, 1, 9)) &&
    (value.item === undefined || (value.page !== undefined && number(value.item, 1, 12)));
}
export function isSourceDefinition(value: unknown): value is SourceDefinition {
  return shape(value, ['schema', 'name', 'publisher', 'platform', 'version', 'capability', 'fields']) &&
    value.schema === 1 && value.capability === 'preview_examples' && number(value.version, 1, 65_535) &&
    text(value.name, 80) && text(value.publisher, 80) && text(value.platform, 80) &&
    shape(value.fields, sourceFields) && Object.values(value.fields).every(name => typeof name === 'string' && /^[A-Za-z][A-Za-z0-9_]{0,39}$/.test(name)) &&
    new Set(Object.values(value.fields)).size === sourceFields.length;
}
function observation(value: unknown) {
  return shape(value, ['title', 'employer', 'location', 'status', 'positions']) &&
    text(value.title, 200) && text(value.employer, 200) && text(value.location, 200) && allowed(value.status, ['open', 'closed']) &&
    Array.isArray(value.positions) && value.positions.length > 0 && value.positions.length <= 96 &&
    value.positions.every(position => shape(position, ['page', 'item']) && number(position.page, 1, 8) && number(position.item, 1, 12));
}
function opening(value: unknown) {
  return shape(value, ['id', 'observations']) && text(value.id, 80) && Array.isArray(value.observations) &&
    value.observations.length > 0 && value.observations.length <= 96 && value.observations.every(observation);
}
function isSourceResult(value: unknown, mode: SourceInput['mode']): value is SourceResult {
  if (shape(value, ['mode', 'state', 'diagnostic']) && value.mode === mode && value.state === 'invalid') {
    return diagnostic(value.diagnostic, mode);
  }
  if (!shape(value, ['mode', 'state', 'coverage', 'counts', 'openings'], ['definition', 'generatedDefinition', 'diagnostic']) ||
    value.mode !== mode || value.state !== 'preview' || !allowed(value.coverage, ['complete', 'partial', 'unavailable'])) return false;
  if (value.coverage === 'complete' ? Object.hasOwn(value, 'diagnostic') : !diagnostic(value.diagnostic, mode)) return false;
  if (mode === 'supplied' || value.coverage !== 'unavailable') {
    if (!isSourceDefinition(value.definition)) return false;
    if (mode === 'create' ? !text(value.generatedDefinition, 4096) : Object.hasOwn(value, 'generatedDefinition')) return false;
  } else if (Object.hasOwn(value, 'definition') || Object.hasOwn(value, 'generatedDefinition')) return false;
  const counts = value.counts;
  return shape(counts, ['checkedPages', 'openings', 'repeats', 'conflicts', 'closed']) &&
    number(counts.checkedPages, value.coverage === 'unavailable' ? 0 : 1, value.coverage === 'unavailable' ? 0 : 8) &&
    ['openings', 'repeats', 'conflicts', 'closed'].every(key => number(counts[key], 0, value.coverage === 'unavailable' ? 0 : 96)) &&
    Array.isArray(value.openings) && value.openings.length === counts.openings && value.openings.every(opening);
}

export function createNativeVacancySourceTrial(call: Invoke = invoke) {
  return async (input: SourceInput): Promise<SourceResult | null> => {
    try {
      const reply = await call('preview_vacancy_source', { input });
      return isSourceResult(reply, input.mode) ? reply : null;
    } catch { return null; }
  };
}
