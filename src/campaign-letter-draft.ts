import type { MaterialOperation } from './campaign-reviewed-material';

export const letterSlots = { opening: 'Opening', motivation: 'Motivation', closing: 'Closing' } as const;
export type LetterSlot = keyof typeof letterSlots;
export type LetterWording = Record<LetterSlot, string>;
const slots = Object.keys(letterSlots) as LetterSlot[];
export const emptyLetterWording = (): LetterWording => ({ opening: '', motivation: '', closing: '' });
export const letterSlotLimit = 2000;
export const validLetterText = (value: unknown): value is string => typeof value === 'string' &&
  [...value].length <= letterSlotLimit && !/[\u0000-\u0009\u000b-\u001f\u007f\p{Cs}]/u.test(value);
export const validLetterId = (value: unknown): value is string => typeof value === 'string' &&
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
export const validWording = (value: unknown): value is LetterWording => object(value) &&
  Object.keys(value).length === slots.length && slots.every(slot => validLetterText(value[slot]));
export const changedLetterSlots = (before: LetterWording, after: LetterWording) =>
  slots.filter(slot => before[slot] !== after[slot]);
export const sameLetterOperation = (value: unknown, expected: MaterialOperation) => object(value) &&
  value.operationId === expected.operationId && value.reviewDigest === expected.reviewDigest;

export type LetterRevision = {
  id: string;
  original: MaterialOperation;
  parent: string | null;
  ordinal: number;
  author: 'local_person';
  savedAt: string;
  before: LetterWording;
  wording: LetterWording;
  changedSlots: LetterSlot[];
};

export function validLetterRevision(value: unknown, original: MaterialOperation): value is LetterRevision {
  if (!object(value) || !validLetterId(value.id) || !sameLetterOperation(value.original, original) ||
      typeof value.ordinal !== 'number' || !Number.isSafeInteger(value.ordinal) || value.ordinal < 1 ||
      !(value.ordinal === 1 ? value.parent === null : validLetterId(value.parent) && value.parent !== value.id) ||
      value.author !== 'local_person' || typeof value.savedAt !== 'string' || !Number.isFinite(Date.parse(value.savedAt)) ||
      !validWording(value.before) || !validWording(value.wording) || !Array.isArray(value.changedSlots)) return false;
  const changed = changedLetterSlots(value.before, value.wording), recorded = value.changedSlots;
  return changed.length > 0 && recorded.length === changed.length && changed.every((slot, i) => recorded[i] === slot) &&
    (value.ordinal !== 1 || !changedLetterSlots(emptyLetterWording(), value.before).length);
}

export type LetterDraftInput = { requestId: string; expectedParent: string | null; wording: LetterWording };
export type LetterDraftOutcome = { status: 'pending' | 'retired' }
  | { status: 'saved'; revision: LetterRevision }
  | { status: 'conflict'; current: LetterRevision };
export type LetterDraftResult = LetterDraftOutcome | { status: 'held' | 'unavailable' | 'later_version' };
export type SaveLetterWording = (input: LetterDraftInput) => Promise<LetterDraftResult>;

export function readLetterDraftResult(value: unknown, original: MaterialOperation, input: LetterDraftInput): LetterDraftOutcome | null {
  if (!object(value) || value.requestId !== input.requestId || !sameLetterOperation(value.original, original) ||
      value.expectedParent !== input.expectedParent || !validWording(value.intended) ||
      changedLetterSlots(value.intended, input.wording).length || !object(value.outcome)) return null;
  const outcome = value.outcome;
  switch (outcome.status) {
    case 'pending': return { status: 'pending' };
    case 'retired': return { status: 'retired' };
    case 'saved':
      if (validLetterRevision(outcome.revision, original) && outcome.revision.parent === input.expectedParent &&
          !changedLetterSlots(outcome.revision.wording, input.wording).length) return { status: 'saved', revision: outcome.revision };
      return null;
    case 'conflict':
      if (validLetterRevision(outcome.current, original) && outcome.current.id !== input.expectedParent) return { status: 'conflict', current: outcome.current };
      return null;
    default: return null;
  }
}
