import { isGoalId } from './local-goals';

type Values = { kind: 'choice'; terms: string[]; alternativeSeparator: string | null }
  | { kind: 'number'; unit: string; rangeSeparator: string | null };
type Phrase = { kind: 'capture'; prefix: string; suffix: string } | { kind: 'exact'; text: string; value: string | null };
type Mode = 'required' | 'preferred';
type Metadata = 'title' | 'location' | 'organization';
type Rule = { kind: 'metadata'; field: Metadata; accepted: string; values: Values }
  | { kind: 'offer'; phrases: Phrase[]; accepted: string; values: Values }
  | { kind: 'employer'; clauses: { force: Mode | 'waived'; phrase: Phrase }[]; factPhrases: Phrase[]; factExhaustive: boolean; values: Values };
export type FactRef = { id: string; revision: string };
export type MatchingPlan = {
  criteria: { key: string; label: string; mode: Mode; rule: Rule }[];
  selectedFacts: FactRef[];
  unknownEvidence: 'ask' | 'skip';
  coverage: { headings: string[]; obligationMarkers: string[]; contextSentences: string[]; noRequirementsSentences: string[] };
  semantic?: { connectionId: string; connectionGeneration: string; permission: 'review' | 'delegate'; criteria: string[]; maxInterpretations: number; sourceRules?: unknown[] };
};
export type CriterionDraft = {
  kind: Metadata | 'hours' | 'skill' | 'condition' | 'offer' | 'employer'; mode: Mode; label: string; accepted: string; format: 'text' | 'number';
  unit: string; rangeSeparator: string; postingPrefix: string; factPrefix: string;
};
export type MatchingDraft = {
  enabled: boolean; criteria: CriterionDraft[]; selectedFacts: FactRef[];
  unknownEvidence: MatchingPlan['unknownEvidence']; headings: string; markers: string;
  interpretation: 'off' | 'review' | 'delegate'; maxInterpretations: string;
};
export const newCriterion = (): CriterionDraft => ({ kind: 'condition', mode: 'required', label: '', accepted: '',
  format: 'text', unit: '', rangeSeparator: '', postingPrefix: '', factPrefix: '' });
export const newMatching = (): MatchingDraft => ({ enabled: false, criteria: [newCriterion()], selectedFacts: [],
  unknownEvidence: 'ask', headings: 'Requirements, Qualifications, What you will bring, Your profile, Requisiti, Qualifiche, Ihr Profil, Voraussetzungen, Profil recherché, Qualifications requises',
  markers: 'required, require, must, mandatory, preferred, desirable, requisiti, richiesto, richiesta, erforderlich, vorausgesetzt, exigé, requis',
  interpretation: 'off', maxInterpretations: '1' });

const bytes = (value: string) => new TextEncoder().encode(value).length;
function clean(value: string, limit: number) {
  return value.trim().length > 0 && bytes(value) <= limit && !/[\p{Cc}\p{Cs}]/u.test(value);
}
const tokens = (raw: string) => raw.split(',').map(s => s.trim()).filter(Boolean);

export function prepareMatching(draft: MatchingDraft, connection?: { id: string; generation: string }): MatchingPlan | undefined {
  if (!draft.enabled) return undefined;
  const criteria = draft.criteria.map((item, index) => {
    const fail = (field: string): never => { throw new Error('Criterion ' + (index + 1) + ': ' + field); };
    const simple = ['condition','hours','skill'].includes(item.kind);
    const label = item.label.trim() || (item.kind === 'hours' ? 'Weekly hours' : item.kind === 'employer' && item.format === 'number' ? '' : item.accepted.trim());
    if (!clean(label, 120)) fail('enter a short name.');
    const accepted = item.accepted.trim();
    if (simple) {
      let rule: Rule;
      if (item.kind === 'hours') {
        const hours = /^(\d{1,3})(?:\s*(?:to|[-–])\s*(\d{1,3}))?$/iu.exec(accepted);
        if (!hours || Number(hours[1]) > Number(hours[2] ?? hours[1]) || Number(hours[2] ?? hours[1]) > 168) return fail('enter weekly hours such as 20 or 18–24.');
        const amount = hours[2] ? hours[1] + ' to ' + hours[2] : hours[1];
        rule = { kind: 'offer', accepted: amount + ' hours', values: { kind: 'number', unit: 'hours', rangeSeparator: ' to ' },
          phrases: [['Weekly hours: ', ''], ['The working week is ', '.'], ['The role offers ', ' per week.'],
            ['The position offers ', ' per week.']].map(([prefix, suffix]) => ({kind: 'capture' as const, prefix, suffix})) };
      } else {
        if (!clean(accepted, 100)) return fail('enter the condition or skill to assess.');
        const values: Values = { kind: 'choice', terms: [accepted], alternativeSeparator: null };
        const exact = (text: string): Phrase => ({ kind: 'exact', text, value: accepted });
        if (item.kind === 'skill') {
          rule = { kind: 'employer', values, factExhaustive: false,
            clauses: [
              { force: 'required', phrase: exact('Experience with ' + accepted + ' is required.') },
              { force: 'required', phrase: exact('We require experience with ' + accepted + '.') },
              { force: 'required', phrase: exact('Required skill: ' + accepted) },
              { force: 'preferred', phrase: exact('Familiarity with ' + accepted + ' is desirable.') },
              { force: 'preferred', phrase: exact('Preferred skill: ' + accepted) },
            ], factPhrases: [exact('I have experience with ' + accepted + '.'), exact('Confirmed skill: ' + accepted),
              exact('Confirmed platform: ' + accepted)] };
        } else rule = { kind: 'offer', accepted, values, phrases: [exact(accepted), exact(accepted + '.')] };
      }
      return { key: 'criterion_' + (index + 1), label, mode: item.mode, rule };
    }
    const metadata = item.kind !== 'offer' && item.kind !== 'employer';
    const numeric = !metadata && item.format === 'number';
    const terms = tokens(item.accepted);
    let values: Values;
    if (numeric) {
      const unit = item.unit.trim();
      if (!clean(unit, 48)) fail('enter the unit used in the posting.');
      if (item.rangeSeparator && !clean(item.rangeSeparator, 200)) fail('enter a valid range separator.');
      values = { kind: 'number', unit, rangeSeparator: item.rangeSeparator || null };
      if (item.kind === 'offer') {
        const amounts = accepted.endsWith(' ' + unit) ? accepted.slice(0, -unit.length - 1) : '';
        const parts = values.rangeSeparator ? amounts.split(values.rangeSeparator) : [amounts];
        if (parts.length > 2 || parts.some(p => !/^\d{1,8}$/u.test(p)) || Number(parts[0]) > Number(parts.at(-1)))
          fail('enter an amount with its unit, or a range using the selected separator.');
      }
    } else {
      if (!terms.length || terms.length > 16 || terms.some(s => !clean(s, 100)) || new Set(terms).size !== terms.length)
        fail('enter one to sixteen distinct text values.');
      values = { kind: 'choice', terms, alternativeSeparator: terms.length > 1 ? ', ' : null };
    }
    const wanted = numeric ? accepted : terms.join(', ');
    const prefix = (raw: string): Phrase => {
      if (!clean(raw, 200)) fail('enter the words before the value, including any final space.');
      return { kind: 'capture', prefix: raw, suffix: '' };
    };
    let rule: Rule;
    if (item.kind === 'employer') {
      rule = { kind: 'employer', clauses: [{ force: 'required', phrase: prefix(item.postingPrefix) }],
        factPhrases: [prefix(item.factPrefix)], factExhaustive: false, values };
    } else if (item.kind === 'offer') {
      rule = { kind: 'offer', phrases: [prefix(item.postingPrefix)], accepted: wanted, values };
    } else rule = { kind: 'metadata', field: item.kind as Metadata, accepted: wanted, values };
    return { key: 'criterion_' + (index + 1), label, mode: item.mode, rule };
  });
  const headings = tokens(draft.headings), markers = tokens(draft.markers);
  if (!markers.length || markers.length > 16 || headings.length > 12 || [...headings, ...markers].some(s => !clean(s, 100)))
    throw new Error('Enter up to 12 headings and between 1 and 16 words indicating a requirement.');
  if (draft.selectedFacts.length > 32) throw new Error('Choose at most 32 confirmed contributions.');
  let semantic: MatchingPlan['semantic'];
  if (draft.interpretation !== 'off') {
    const keys = criteria.filter(c => c.rule.kind !== 'metadata').map(c => c.key);
    const maxInterpretations = Number(draft.maxInterpretations);
    if (!keys.length) throw new Error('Add a posting condition or skill to use model interpretation.');
    if (!connection || !Number.isInteger(maxInterpretations) || maxInterpretations < 1 || maxInterpretations > 64)
      throw new Error('Choose a model connection and between 1 and 64 interpretations.');
    semantic = { connectionId: connection.id, connectionGeneration: connection.generation, criteria: keys,
      maxInterpretations, permission: draft.interpretation };
  }
  return { criteria, selectedFacts: draft.selectedFacts.map(ref => ({ ...ref })), unknownEvidence: draft.unknownEvidence,
    ...(semantic ? { semantic } : {}),
    coverage: { headings, obligationMarkers: markers, contextSentences: [], noRequirementsSentences: [] } };
}

function object(v: unknown): v is Record<string, unknown> { return typeof v === 'object' && v !== null && !Array.isArray(v); }
const strings = (v: unknown): v is string[] => Array.isArray(v) && v.every(s => typeof s === 'string');
const optionalText = (v: unknown) => v == null || typeof v === 'string';
function phrase(v: unknown) {
  return object(v) && ((v.kind === 'exact' && typeof v.text === 'string' && optionalText(v.value))
    || (v.kind === 'capture' && typeof v.prefix === 'string' && typeof v.suffix === 'string'));
}
function rule(v: unknown) {
  if (!object(v) || !object(v.values)) return false;
  const values = v.values;
  if (!(values.kind === 'choice' && strings(values.terms) && optionalText(values.alternativeSeparator))
    && !(values.kind === 'number' && typeof values.unit === 'string' && optionalText(values.rangeSeparator))) return false;
  if (v.kind === 'metadata') return ['title', 'organization', 'location'].includes(String(v.field)) && typeof v.accepted === 'string';
  if (v.kind === 'offer') return Array.isArray(v.phrases) && v.phrases.every(phrase) && typeof v.accepted === 'string';
  return v.kind === 'employer' && Array.isArray(v.factPhrases) && v.factPhrases.every(phrase) && typeof v.factExhaustive === 'boolean'
    && Array.isArray(v.clauses) && v.clauses.every(c => object(c) && ['required', 'preferred', 'waived'].includes(String(c.force)) && phrase(c.phrase));
}
export function isMatchingPlan(v: unknown): v is MatchingPlan {
  return object(v) && (v.unknownEvidence === 'ask' || v.unknownEvidence === 'skip')
    && (v.semantic === undefined || (object(v.semantic) && isGoalId(v.semantic.connectionId) && isGoalId(v.semantic.connectionGeneration)
       && ['review','delegate'].includes(String(v.semantic.permission)) && strings(v.semantic.criteria) && Number.isInteger(v.semantic.maxInterpretations)))
    && object(v.coverage) && [v.coverage.headings, v.coverage.obligationMarkers, v.coverage.contextSentences, v.coverage.noRequirementsSentences].every(strings)
    && Array.isArray(v.selectedFacts) && v.selectedFacts.length <= 32 && v.selectedFacts.every(f => object(f) && isGoalId(f.id) && isGoalId(f.revision))
    && Array.isArray(v.criteria) && v.criteria.length > 0 && v.criteria.length <= 24
    && v.criteria.every(c => object(c) && typeof c.label === 'string' && typeof c.key === 'string' && (c.mode === 'required' || c.mode === 'preferred')
       && rule(c.rule));
}

export function sameMatching(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (Array.isArray(left) && Array.isArray(right))
    return left.length === right.length && left.every((item, i) => sameMatching(item, right[i]));
  if (!object(left) || !object(right)) return false;
  const keys = Object.keys(left);
  return keys.length === Object.keys(right).length && keys.every(key => Object.hasOwn(right, key) && sameMatching(left[key], right[key]));
}
