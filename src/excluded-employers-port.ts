import type { PrivateExperiencePort } from './private-experience';

declare const selectorKind: unique symbol;

/** Selectors are issued by the controlled native owner for a live view. */
export type ExclusionSelector<Kind extends string> = string & { readonly [selectorKind]: Kind };
export type ExclusionScope = 'this-goal' | 'all-goals';

export type ExclusionOwner = {
  account: string;
  applicant: string;
  goal: string;
};

export type VerifiedEmployer = {
  name: string;
  officialDomain: string;
  officialCue: string;
};

type DecisionFacts = {
  employer: VerifiedEmployer;
  scope: ExclusionScope;
  committedAt: string;
};

export type ActiveExclusion = DecisionFacts & { state: 'active' };
export type ClosedExclusion = DecisionFacts & { state: 'closed'; closedAt: string };
export type ExclusionDecision = ActiveExclusion | ClosedExclusion;

type Coverage = { applicableCoverage: readonly ExclusionScope[] };
export type EarlierApplication =
  | { status: 'accepted'; history: ExclusionSelector<'application-history'>; title: string; acceptedAt: string }
  | { status: 'unavailable' };

export type ExclusionRow = Coverage & { note?: string; history?: ExclusionSelector<'application-history'> } & (
  | ActiveExclusion & { selector: ExclusionSelector<'decision-row'> }
  | ClosedExclusion
);

export type OriginalExclusionOperation = {
  kind: 'exclusion' | 'reinstatement';
  employer: VerifiedEmployer;
  scope: ExclusionScope;
  selector: ExclusionSelector<'original'>;
};

export type ExclusionOutcome =
  | { status: 'not-confirmed' | 'not-applied' | 'refused' }
  | Coverage & { status: 'excluded' | 'already-excluded'; decision: ExclusionDecision }
  | Coverage & { status: 'reinstated'; decision: ClosedExclusion };

type HeldReview = { status: 'unavailable' };
type ReadyReview = { status: 'ready'; owner: ExclusionOwner; original: ExclusionSelector<'original'> };

type SavedEmployerReview = ReadyReview & Coverage & {
  employer: VerifiedEmployer;
  review: ExclusionSelector<'exclusion-review'>;
};
type ReinstatementReview = ReadyReview & {
  decision: ActiveExclusion;
  remaining: readonly ExclusionScope[];
  review: ExclusionSelector<'reinstatement-review'>;
};

type ShelfPage = {
  owner: ExclusionOwner;
  originals: readonly OriginalExclusionOperation[];
  next: ExclusionSelector<'shelf-page'> | null;
} & (
  | { status: 'available'; decisions: readonly ExclusionRow[] }
  | { status: 'unresolved' }
);

interface OriginalDecisionReader {
  checkOriginal(original: ExclusionSelector<'original'>, view: AbortSignal): Promise<ExclusionOutcome>;
}

/**
 * Each port is bound to the exact original native entry. A view signal retires
 * selectors and suppresses disclosure on departure. Confirm may already have
 * been admitted and must then settle in native custody under its original.
 * Check is passive and its selector is available before a reply can be lost.
 */
export interface SavedEmployerExclusionPort extends OriginalDecisionReader {
  privateExperience?: PrivateExperiencePort;
  identifySavedEmployer(evidence: string, view: AbortSignal): Promise<
    { status: 'verified'; employer: VerifiedEmployer } | HeldReview
  >;
  reviewSavedEmployer(evidence: string, view: AbortSignal): Promise<SavedEmployerReview | HeldReview>;
  confirmExclusion(review: ExclusionSelector<'exclusion-review'>, scope: ExclusionScope, view: AbortSignal): Promise<ExclusionOutcome>;
}

export interface ExcludedEmployersPort extends OriginalDecisionReader {
  privateExperience?: PrivateExperiencePort;
  readEarlierApplication?(history: ExclusionSelector<'application-history'>, view: AbortSignal): Promise<EarlierApplication>;
  readShelf(after: ExclusionSelector<'shelf-page'> | null, view: AbortSignal): Promise<ShelfPage | HeldReview>;
  reviewReinstatement(decision: ExclusionSelector<'decision-row'>, view: AbortSignal): Promise<ReinstatementReview | HeldReview>;
  confirmReinstatement(review: ExclusionSelector<'reinstatement-review'>, view: AbortSignal): Promise<ExclusionOutcome>;
}
