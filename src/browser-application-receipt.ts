import type { AttemptDocument } from './application-delivery';
import type { FormReport } from './filled-form';

export type BrowserReceipt = {
  id: string;
  origin: string | null;
  requestId: string | null;
  documents?: AttemptDocument[];
  browserDigest: string;
  revision: number;
  phase: 'placement_uncertain' | 'placed' | 'approved' | 'placement_stopped' | 'stopped' | 'uncertain' | 'confirmed';
  /** What the person answered about the form, when they stopped it. */
  report?: FormReport;
  /** A command of the browser host may still be running for this form. */
  working?: boolean;
};

type Evidence = BrowserReceipt & { providerReceipt?: string };

// A read can skip checkpoints. Stops are terminal and cannot follow a submission claim. An
// unconfirmed status which is the person's own answer is not a claim, and they can correct it.
const later: Record<BrowserReceipt['phase'], BrowserReceipt['phase'][]> = {
  placement_uncertain: ['placement_stopped', 'placed', 'approved', 'stopped', 'uncertain', 'confirmed'],
  placed: ['approved', 'stopped', 'uncertain', 'confirmed'],
  approved: ['stopped', 'uncertain', 'confirmed'],
  placement_stopped: [],
  stopped: [],
  uncertain: ['confirmed'],
  confirmed: [],
};

export function sameOrLaterReceipt(before: Evidence, after: Evidence): boolean {
  const files = before.documents ?? [];
  const observed = after.documents ?? [];
  return before.id === after.id && before.browserDigest === after.browserDigest
    && before.origin === after.origin && before.requestId === after.requestId
    && after.revision >= before.revision
    && (after.phase === before.phase || (after.revision > before.revision && (later[before.phase].includes(after.phase)
      || (before.phase === 'uncertain' && !!before.report && after.phase === 'stopped'))))
    && (before.phase !== 'confirmed' || before.providerReceipt === after.providerReceipt)
    && files.length === observed.length && files.every((file, index) => {
      const current = observed[index];
      return current.controlId === file.controlId && current.fileVersionId === file.fileVersionId
        && current.role === file.role && current.filename === file.filename && current.contentDigest === file.contentDigest;
    });
}
