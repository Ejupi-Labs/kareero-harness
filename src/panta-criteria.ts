import { isGoalId } from './local-goals';
import type { VacancyBrief } from './vacancy-reads';

export const pantaCantons: Record<string, string> = {
  AG: 'Aargau', AI: 'Appenzell Innerrhoden', AR: 'Appenzell Ausserrhoden', BE: 'Bern',
  BL: 'Basel-Landschaft', BS: 'Basel-Stadt', FR: 'Fribourg', GE: 'Geneva', GL: 'Glarus',
  GR: 'Graubünden', JU: 'Jura', LU: 'Lucerne', NE: 'Neuchâtel', NW: 'Nidwalden', OW: 'Obwalden',
  SG: 'St. Gallen', SH: 'Schaffhausen', SO: 'Solothurn', SZ: 'Schwyz', TG: 'Thurgau', TI: 'Ticino',
  UR: 'Uri', VD: 'Vaud', VS: 'Valais', ZG: 'Zug', ZH: 'Zürich',
};
export const pantaLocations = {
  physical_ch: 'Physical workplace in Switzerland',
  remote_ch_eligible: 'Remote from Switzerland',
  multi_country_ch: 'Switzerland among several countries',
};
/** `copiedCriteria` came with a copy of the data. They are only for reading, never for use. */
export type PantaCriteriaSnapshot = { goalId: string; revision: string; requestId: string | null; criteria: VacancyBrief | null;
  copiedCriteria?: VacancyBrief };

function fields(value: unknown, keys: string[]): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    && Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

// The native ReviewedBrief remains authoritative. Reject a snapshot or working value
// that would need normalization, or that cannot map exactly back to the form.
export function isPantaCriteria(value: unknown): value is VacancyBrief {
  if (!fields(value, ['terms', 'canton', 'location', 'internshipOnly'])) return false;
  const { terms, canton, location, internshipOnly } = value;
  return typeof terms === 'string' && terms === terms.trim() && terms.length > 0
    && new TextEncoder().encode(terms).length <= 200 && terms.split(/ +/u).length <= 12
    && /\p{Alphabetic}/u.test(terms) && /^[\p{Alphabetic}\p{Number} '\-’+#./&]+$/u.test(terms)
    && !terms.includes('//') && !terms.split(/ +/u).some(term => /^(?:\/|\.\/|\.\.\/|www\.)/iu.test(term))
    && (terms.match(/[0-9]/gu)?.length ?? 0) < 7
    && (canton === null || typeof canton === 'string' && Object.hasOwn(pantaCantons, canton))
    && (location === null || typeof location === 'string' && Object.hasOwn(pantaLocations, location))
    && typeof internshipOnly === 'boolean';
}
export function isPantaCriteriaSnapshot(value: unknown, goalId: string): value is PantaCriteriaSnapshot {
  const copied = typeof value === 'object' && value !== null && Object.hasOwn(value, 'copiedCriteria');
  if (!isGoalId(goalId) || !fields(value, ['goalId', 'revision', 'requestId', 'criteria', ...(copied ? ['copiedCriteria'] : [])])
    || value.goalId !== goalId) return false;
  if (copied && (value.revision === 'initial' || value.criteria !== null || !isPantaCriteria(value.copiedCriteria))) return false;
  if (value.revision === 'initial') return value.requestId === null && value.criteria === null;
  return isGoalId(value.revision) && isGoalId(value.requestId) && (value.criteria === null || isPantaCriteria(value.criteria));
}
export function samePantaCriteria(a: VacancyBrief | null, b: VacancyBrief | null) {
  return a === null || b === null ? a === b : a.terms === b.terms && a.canton === b.canton
    && a.location === b.location && a.internshipOnly === b.internshipOnly;
}
