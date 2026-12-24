import type { AssessmentScope } from './local-assessments';
import { isPacketOperation, type Operation } from './local-packets';

type Slot = Operation | null | 'unreadable';

// The slot is only a way to ask native Check about a specific attempt. It never
// contains the review or decides whether a version exists.
export function enteredPacketRecovery(doc: Document, scope: AssessmentScope, key: string) {
  function read(): Slot {
    try {
      const raw = doc.defaultView!.localStorage.getItem(key);
      if (raw === null) return null;
      const item: unknown = JSON.parse(raw);
      return isPacketOperation(item, scope) && Object.keys(item).length === 4 ? item : 'unreadable';
    } catch {
      return 'unreadable';
    }
  }

  function matches(attempt: Operation) {
    const current = read();
    return !!current && current !== 'unreadable' && current.operationId === attempt.operationId &&
      current.digest === attempt.digest && isPacketOperation(attempt, scope);
  }

  function reserve(attempt: Operation): 'ready' | 'unavailable' | Operation {
    const existing = read();
    if (existing === 'unreadable' || !isPacketOperation(attempt, scope)) return 'unavailable';
    if (existing) return existing;
    const { goalId, vacancyId, operationId, digest } = attempt;
    try {
      doc.defaultView!.localStorage.setItem(key, JSON.stringify({ goalId, vacancyId, operationId, digest }));
    } catch {
      return 'unavailable';
    }
    return matches(attempt) ? 'ready' : 'unavailable';
  }

  function clear(attempt: Operation) {
    if (!matches(attempt)) return false;
    try {
      doc.defaultView!.localStorage.removeItem(key);
      return read() === null;
    } catch {
      return false;
    }
  }

  return { read, matches, reserve, clear };
}
