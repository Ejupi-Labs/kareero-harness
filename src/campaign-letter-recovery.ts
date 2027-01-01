import { changedLetterSlots, readLetterDraftResult, sameLetterOperation, validLetterId, validWording,
  type LetterDraftInput, type LetterDraftOutcome } from './campaign-letter-draft';
import type { MaterialOperation } from './campaign-reviewed-material';
import type { Invoke } from './local-goals';
import { isLaterVersion } from './document-lines';

type Scope = { goal: string; original: MaterialOperation };
type Row = { input: LetterDraftInput; outcome: LetterDraftOutcome };
type Page = { saves: Row[]; nextBefore: string | null };
type Check = { status: 'unavailable' | 'unobserved' | 'later_version' } | { status: 'recorded'; outcome: LetterDraftOutcome; canContinue: boolean };
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const cursor = (value: unknown): value is string => typeof value === 'string' && /^[1-9][0-9]{0,18}$/u.test(value) && BigInt(value) <= 9223372036854775807n;

export function createLetterRecovery(call: Invoke, scope: Scope) {
  async function invoke(command: string, input: object) {
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      return await Promise.race([call(command, { input: { ...scope, ...input } }),
        new Promise<null>(resolve => { timer = setTimeout(() => resolve(null), 10_000); })]);
    } catch (reason) { return isLaterVersion(reason) ? reason : null; } finally { clearTimeout(timer); }
  }
  async function resolve(command: string, input: LetterDraftInput): Promise<Check> {
    const reply = await invoke(command, input);
    if (isLaterVersion(reply)) return { status: 'later_version' };
    if (!object(reply) || !object(reply.input) || !object(reply.result)) return { status: 'unavailable' };
    const exact = reply.input;
    if (exact.goal !== scope.goal || !sameLetterOperation(exact.original, scope.original) || exact.requestId !== input.requestId ||
        exact.expectedParent !== input.expectedParent || !validWording(exact.wording) || changedLetterSlots(exact.wording, input.wording).length) return { status: 'unavailable' };
    const result = reply.result;
    if (result.status === 'unobserved') return { status: 'unobserved' };
    const outcome = readLetterDraftResult(result.save, scope.original, input);
    if (result.status !== 'recorded' || !outcome || typeof result.canContinue !== 'boolean' ||
        result.canContinue && (outcome.status !== 'pending' || command !== 'check_campaign_letter_draft_save')) return { status: 'unavailable' };
    return { status: 'recorded', outcome, canContinue: result.canContinue };
  }
  return {
    async history(before: string | null): Promise<Page | 'later_version' | null> {
      const reply = await invoke('read_campaign_letter_draft_saves', { before });
      if (isLaterVersion(reply)) return 'later_version';
      if (!object(reply) || reply.goal !== scope.goal || !sameLetterOperation(reply.original, scope.original) || !Array.isArray(reply.saves) ||
          reply.saves.length > 10 || !(reply.nextBefore === null || cursor(reply.nextBefore) && reply.saves.length === 10 &&
          (before === null || BigInt(reply.nextBefore) < BigInt(before)))) return null;
      const saves: Row[] = [];
      for (const raw of reply.saves) {
        if (!object(raw) || !validLetterId(raw.requestId) || !(raw.expectedParent === null || validLetterId(raw.expectedParent)) ||
            !validWording(raw.intended) || saves.some(row => row.input.requestId === raw.requestId)) return null;
        const input = { requestId: raw.requestId, expectedParent: raw.expectedParent, wording: raw.intended };
        const outcome = readLetterDraftResult(raw, scope.original, input);
        if (!outcome) return null;
        saves.push({ input, outcome });
      }
      return { saves, nextBefore: reply.nextBefore };
    },
    check: (input: LetterDraftInput) => resolve('check_campaign_letter_draft_save', input),
    continue: (input: LetterDraftInput) => resolve('continue_campaign_letter_draft_save', input),
  };
}
export type LetterRecovery = ReturnType<typeof createLetterRecovery>;
