export type Importance = 1 | 2 | 3;
export type Direction = 'supports' | 'opposes';

export interface Criterion {
  id: string;
  text: string;
  team: string | null;
  importance: Importance;
}

export type CriterionDraft = Omit<Criterion, 'id'> & { id?: string };

export interface Passage {
  description: string;
  sourceType: string;
  url: string;
  quote: string;
  accessed: string;
  published: string | null;
  team: string | null;
}

export interface JudgmentView {
  id: string;
  criterion: string;
  direction: Direction;
  passage: Passage;
  official: boolean;
  at: number;
  status: 'active' | 'officialUnavailable' | 'criterionReplaced' | 'corrected' | 'withdrawn';
  statusAt: number | null;
}

export type Components = Record<'favorable' | 'contrary' | 'conflicting' | 'unknown', number>;

export interface CriterionResult {
  criterion: Criterion;
  outcome: keyof Components;
  judgments: JudgmentView[];
}

export interface Assessment {
  criteriaRevision: number;
  criteriaEffectiveAt: number | null;
  evidenceRevision: number;
  components: Components;
  attention: number | null;
  criteria: CriterionResult[];
}

export interface Comparison {
  label: string;
  authorityUrl: string;
  attention: number | null;
  components: Components;
}

export interface HistoryEntry {
  position: number;
  at: number;
  kind: PriorityChange['kind'];
  assessment: Assessment;
  evidence: JudgmentView[];
}

export interface OfficialView {
  passage: Passage;
  outcome: 'confirmed' | 'unchanged' | 'changed' | 'unavailable' | 'wrongPublisher';
  observedAt: number;
}

export interface PriorityView {
  assessment: Assessment;
  comparison: Comparison[];
  official: OfficialView | null;
  pendingRequestId?: string;
}

export type PrioritySource = { kind: 'official' } | { kind: 'personal' } & Passage;
export type PriorityChange =
  | { kind: 'criteria'; criteria: CriterionDraft[] }
  | { kind: 'add'; criterion: string; direction: Direction; source: PrioritySource }
  | { kind: 'correct'; judgment: string; direction: Direction; source: PrioritySource }
  | { kind: 'withdraw'; judgment: string };

export interface PriorityReview {
  requestId: string;
  firstSave: boolean;
  assessment: Assessment;
  comparison: Comparison[];
}

export type PriorityOutcome =
  | { kind: 'saved'; view: PriorityView }
  | { kind: 'absent' | 'unresolved' | 'stale' };

export interface PriorityHistory {
  entries: HistoryEntry[];
  after: number | null;
}

export interface CompanyPrioritiesPort {
  read(): Promise<PriorityView>;
  review(change: PriorityChange): Promise<PriorityReview>;
  save(requestId: string): Promise<PriorityOutcome>;
  check(requestId: string): Promise<PriorityOutcome>;
  history(after: number | null): Promise<PriorityHistory>;
}
