/** Closed intent and evidence types for the saved CV inspection view. */
export type InspectionId = string;
export type Digest = string;

export interface ReviewKey {
  operationId: InspectionId;
  reviewDigest: Digest;
}

export interface SavedOpportunity {
  goalId: InspectionId;
  context: { kind: 'campaign'; campaignId: InspectionId } | { kind: 'panta'; pantaContextId: InspectionId };
  assessmentId: InspectionId;
  vacancyId: InspectionId;
  postingIndex: number | null;
  selectionRevision: Digest;
  observation: {
    authority: string;
    tenant: string;
    postingId: string;
    verificationId: InspectionId;
    responseSha256: Digest;
    contentSha256: Digest;
    textSha256: Digest;
  };
}

export interface SavedBinding {
  opportunity: SavedOpportunity;
  review: ReviewKey;
  generatedOrigin: ReviewKey;
  fileVersionId: InspectionId;
  filename: string;
  format: 'docx';
  interpretation: 'document';
  byteLength: number;
  contentDigest: Digest;
  lineage:
    | { kind: 'legacy'; proof: 'saved_under_v1' | 'generic_save_under_v2' }
    | {
      kind: 'draft';
      claimId: InspectionId;
      draftId: InspectionId;
      root: ReviewKey;
      revisionId: InspectionId;
      parentRevisionId: InspectionId | null;
      exportedReview: ReviewKey;
    };
}

export type AdmissionIntent = { action: 'start' } | { action: 'retry'; expectedPredecessor: InspectionId };

export interface AdmissionRequest {
  operationId: InspectionId;
  binding: SavedBinding;
  intent: AdmissionIntent;
}

export interface AdmissionContinuation {
  request: AdmissionRequest;
  attemptId: InspectionId;
  requestedConfiguration: Digest;
  reservationDigest: Digest;
}

export type AdmissionCheck =
  | { kind: 'saved_binding'; binding: SavedBinding }
  | { kind: 'original_operation'; request: AdmissionRequest }
  | { kind: 'original_reservation'; reservation: AdmissionContinuation }
  | { kind: 'admission_winner'; request: AdmissionRequest };

export type UnresolvedReason =
  | 'binding_unconfirmed' | 'inspection_state_unreadable' | 'admission_ambiguous'
  | 'operation_unobserved' | 'changed_intent' | 'attempt_already_exists'
  | 'cleanup_unconfirmed' | 'retry_unavailable' | 'predecessor_unconfirmed'
  | 'attempt_fenced' | 'evidence_unconfirmed' | 'configuration_unavailable'
  | 'revision_changed' | 'review_incomplete' | 'decision_pending';

export type AttemptStage = 'admitted' | 'rendering' | 'text_compared' | 'pages_ready';
export type AttemptStatus = { kind: 'open' } | { kind: 'finished' } | {
  kind: 'ended';
  reason: 'render_failed' | 'timed_out' | 'interrupted' | 'custody_unconfirmed' | 'evidence_unavailable';
  cleanup: 'unknown' | 'exited' | 'contained';
};

export interface TextEvidence {
  attemptId: InspectionId;
  inputDigest: Digest;
  outputDigest: Digest;
  orderedTextDigest: Digest;
  comparisonDigest: Digest;
  matches: boolean;
}

export interface DisplayTextEvidence {
  evidence: TextEvidence;
  orderedText: string;
}

export interface EvidenceKey {
  attemptId: InspectionId;
  outputDigest: Digest;
  pageSetDigest: Digest;
  comparisonDigest: Digest;
  coverageDigest: Digest;
}

export interface PageKey {
  ordinal: number;
  imageDigest: Digest;
  textDigest: Digest;
}

export interface PageEvidence {
  key: PageKey;
  width: number;
  height: number;
}

export interface ComponentIdentity {
  name: string;
  version: string;
  artifactDigest: Digest;
}

export interface PageSet {
  key: EvidenceKey;
  render: {
    configurationDigest: Digest;
    renderer: ComponentIdentity;
    decoder: ComponentIdentity;
    decoderLibrary: ComponentIdentity;
    effectiveFonts: readonly { face: ComponentIdentity; faceIndex: number; role: 'regular' | 'bold' | 'fallback' }[];
    outputFormat: 'pdf';
  };
  pages: readonly PageEvidence[];
  textMatches: boolean;
  coverageComplete: boolean;
}

export interface ResumePosition {
  evidence: EvidenceKey;
  page: PageKey;
}

export interface DisplayPage extends PageEvidence {
  evidence: EvidenceKey;
  /** A native-provided, local image display payload. */
  imageData: string | null;
  text: string;
}

export const pageCheckNames = {
  readability: 'Readability',
  clipping: 'Clipping',
  overlap: 'Overlap',
  glyphs: 'Missing or broken glyphs',
  blank_page: 'Blank page',
  frame_and_margins: 'Frame and margins',
  heading_adjacency: 'Heading adjacency',
  continuity: 'Continuity on this page',
  approved_content: 'Approved name, contact and sections',
  continuity_from_previous: 'Continuity from the previous page',
  continuity_to_next: 'Continuity to the next page',
} as const;

export type PageCheckKind = keyof typeof pageCheckNames;
export type CheckState = 'completed' | 'problem' | 'unverified';

export function requiredChecks(ordinal: number, count: number): PageCheckKind[] {
  return (Object.keys(pageCheckNames) as PageCheckKind[]).filter(kind =>
    (kind !== 'continuity_from_previous' || ordinal > 1)
    && (kind !== 'continuity_to_next' || ordinal < count));
}

export interface PageCheck {
  page: PageKey;
  kind: PageCheckKind;
  state: CheckState;
}

export type FindingLocation =
  | { kind: 'page'; page: PageKey }
  | { kind: 'section'; section: string }
  | { kind: 'unverified' };

export interface Finding {
  id: InspectionId;
  checkName: string;
  state: CheckState;
  reason: string;
  location: FindingLocation;
  recovery: string;
  expectedPassages: readonly string[];
}

export type Disposition = { kind: 'reviewed' } | { kind: 'incomplete'; finding: Finding };

export interface DecisionRequest {
  operationId: InspectionId;
  binding: SavedBinding;
  evidence: EvidenceKey;
  settlementRevision: number;
  disposition: Disposition;
}

export interface Decision {
  request: DecisionRequest;
  pageCount: number;
  reviewer: { name: string; time: string };
  checks: readonly PageCheck[];
  findings: readonly Finding[];
}

export type DecisionReadback =
  | { outcome: 'pending'; request: DecisionRequest }
  | { outcome: 'committed'; decision: Decision }
  | { outcome: 'refused'; request: DecisionRequest; reason: UnresolvedReason }
  | { outcome: 'unconfirmed'; reason: UnresolvedReason };

export type SettledDecisionReadback = Extract<DecisionReadback, { outcome: 'committed' | 'refused' }>;

export interface AttemptReadback {
  request: AdmissionRequest;
  attemptId: InspectionId;
  requestedConfiguration: Digest;
  configurationCurrent: boolean;
  reservationDigest: Digest | null;
  stage: AttemptStage;
  status: AttemptStatus;
  retryEligible: boolean;
  textEvidence: TextEvidence | null;
  textEvidenceCurrent: boolean;
  pages: PageSet | null;
  position: ResumePosition | null;
  /** Durable ordering for visits, independent of check and decision revisions. */
  positionRevision: number;
  positionVisitId?: InspectionId;
  checks: readonly PageCheck[];
  findings: readonly Finding[];
  settlementRevision: number;
  evidenceCurrent: boolean;
  decision: Decision | null;
  pendingDecision: DecisionRequest | null;
  decisionRecovery: SettledDecisionReadback | null;
}

export type AdmissionReadback =
  | { outcome: 'uninspected' }
  | { outcome: 'operation_absent'; request: AdmissionRequest }
  | { outcome: 'start_reserved' | 'retry_reserved'; continuation: AdmissionContinuation }
  | { outcome: 'reservation_held'; reservation: AdmissionContinuation; publicationFenced: boolean; reason: UnresolvedReason }
  | { outcome: 'retry_predecessor_eligible'; request: AdmissionRequest; attempt: AttemptReadback }
  | { outcome: 'confirmed'; attempt: AttemptReadback }
  | { outcome: 'unconfirmed'; reason: UnresolvedReason };

export interface AdmissionRefusal {
  request: AdmissionRequest;
  reason: UnresolvedReason;
}

export type AdmissionResult =
  | { outcome: 'admitted' | 'replay' | 'existing' | 'superseded'; attempt: AttemptReadback }
  | { outcome: 'refused'; reason: UnresolvedReason }
  | { outcome: 'unconfirmed'; request: AdmissionRequest; reason: UnresolvedReason };

export interface PositionOrder {
  /** The admission operation that owns this attempt. */
  operationId: InspectionId;
  /** Issued by native storage before publication. */
  revision: number;
  visitId: InspectionId;
}

export interface PositionVisit {
  id: InspectionId;
  predecessorId?: InspectionId;
}

export type PositionReservation =
  | { outcome: 'reserved'; position: ResumePosition; order: PositionOrder;
    retiredPredecessor?: Omit<PositionOrder, 'visitId'> & { visitId?: InspectionId } }
  | { outcome: 'refused' | 'unconfirmed'; reason: UnresolvedReason };

export type PositionWrite =
  | { outcome: 'saved'; position: ResumePosition; order: PositionOrder }
  | { outcome: 'refused' | 'unconfirmed'; reason: UnresolvedReason };

export interface InspectionService {
  check(query: AdmissionCheck): Promise<AdmissionReadback>;
  /** Initial Start or Retry delivery, including duplicates of that delivery. */
  admit(request: AdmissionRequest): Promise<AdmissionResult>;
  /** A separate user action using the exact reservation returned by passive Check. */
  continueAdmission(continuation: AdmissionContinuation): Promise<AdmissionResult>;
  readText(binding: SavedBinding, evidence: TextEvidence): Promise<DisplayTextEvidence | null>;
  readPage(binding: SavedBinding, position: ResumePosition): Promise<DisplayPage | null>;
  /** Reserve a native order from the original visit basis or its verified earlier local predecessor. */
  reservePosition(binding: SavedBinding, position: ResumePosition, operationId: InspectionId,
    expectedRevision: number, visit: PositionVisit): Promise<PositionReservation>;
  savePosition(binding: SavedBinding, position: ResumePosition, order: PositionOrder): Promise<PositionWrite>;
  recordCheck(binding: SavedBinding, evidence: EvidenceKey, check: PageCheck): Promise<AdmissionReadback>;
  decide(request: DecisionRequest): Promise<DecisionReadback>;
  checkDecision(request: DecisionRequest): Promise<DecisionReadback>;
  returnToEditor(opportunity: SavedOpportunity): Promise<'opened' | 'unavailable'>;
}
