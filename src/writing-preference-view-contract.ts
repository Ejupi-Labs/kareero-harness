import type { CvDraftWorkspace } from './campaign-cv-draft';
/** The mounted view receives a current native-owned visit through this adapter. */
export type WritingLanguage = 'it' | 'fr-CH';
export type DirectionReference = {
  id: string;
  state: 'current' | 'withdrawn';
  languages: readonly WritingLanguage[];
  confirmedAt: string;
};
export type DirectionRevision = DirectionReference & { text: string };
export type DirectionChange = {
  operation: string;
  action: 'create' | 'revise' | 'withdraw';
  base: string | null;
  text: string;
  languages: readonly WritingLanguage[];
};
export type DirectionSnapshot = {
  current: DirectionRevision | null;
  previous: readonly DirectionReference[];
  pending: DirectionChange | null;
  /** The original request a person can check after reopening. It has no effect on a letter. */
  recentChange?: DirectionChange | null;
};
export type DirectionVisit = {
  visit: string;
  applicantLabel: string;
  snapshot: DirectionSnapshot;
};
export type DirectionOutcome =
  | { kind: 'settled'; visit: string; receipt: { change: DirectionChange; revision: DirectionRevision }; snapshot: DirectionSnapshot }
  /** `busy` means that another operation held the storage and nothing was submitted. */
  | { kind: 'unconfirmed' | 'not_found' | 'conflict' | 'unavailable' | 'busy'; visit: string; change: DirectionChange };

export interface WritingPreferenceAdapter {
  /** The signal belongs to one open attempt and is aborted when that visit retires.
   * Opening creates nothing: `not_set_up` means only an explicit setUp can create storage. */
  open(signal: AbortSignal): Promise<({ kind: 'available' } & DirectionVisit) | { kind: 'not_set_up' } | { kind: 'interrupted' } | { kind: 'refused' } | { kind: 'unavailable' }>;
  /** A person's explicit request to create missing storage. `refused` left existing storage unchanged;
   * `unavailable` was not confirmed and may be requested again. */
  setUp(signal: AbortSignal): Promise<({ kind: 'available' } & DirectionVisit) | { kind: 'refused' } | { kind: 'unavailable' }>;
  /** A person's explicit request to finish a save that stopped. It never takes new wording. */
  finishSave(signal: AbortSignal): Promise<({ kind: 'available' } & DirectionVisit) | { kind: 'refused' } | { kind: 'unavailable' }>;
  current(visit: string): Promise<{ kind: 'available'; visit: string; snapshot: DirectionSnapshot } | { kind: 'unavailable'; visit: string }>;
  commit(visit: string, change: DirectionChange): Promise<DirectionOutcome>;
  check(visit: string, change: DirectionChange): Promise<DirectionOutcome>;
  source(visit: string, revision: string): Promise<{ kind: 'available'; visit: string; revision: DirectionRevision } | { kind: 'unavailable'; visit: string }>;
  retire(visit: string): void;
}
export interface WritingPreferenceViewOptions {
  origin: 'settings' | 'letter';
  adapter: WritingPreferenceAdapter;
  makeOperationId(): string;
  onReturn(restoreFocus: boolean): void;
  onCareerProfile(restoreFocus: boolean): void;
  /** The parent's departure question, asked before its exits remove unsaved wording. */
  workspace?: Pick<CvDraftWorkspace, 'holdLeave'>;
}
export type MountWritingPreferences = (host: HTMLElement, options: WritingPreferenceViewOptions) => { dispose(): void };

/** An optional, explicitly supplied capability and its parent's guarded navigation. */
export type WritingPreferenceAccess = {
  writingPreferences?: WritingPreferenceAdapter;
  onWritingCareerProfile?: (current: () => boolean, holdPreparation?: () => ((restoreFocus: boolean) => void) | null) => void;
};
