import { createWaysAdapter } from './application-ways';
import { invoke } from '@tauri-apps/api/core';
import {
  validSelection,
  matchesManualEvidence,
  type ManualEvidenceExpectation,
  validEvidenceSource,
  type AssessmentScope,
  type Selection,
  type EvidenceSource,
  type PostingChoice,
} from './local-assessments';
import { parseFact, type Fact } from './local-profile-facts';
import { isGoalId } from './local-goals';
import { confirmedAttachmentFolder, sameCapturedVersion, validCapturedAttachmentReply, validateCapturedContext, validateCapturedPacketRecord } from './captured-packet';

export interface FactWording {
  id: string;
  revision: string;
  cv: string;
  letter: string;
  wordingApproved: boolean;
}
export interface PacketDraft {
  selection: Selection;
  baseVersion: number;
  name: string;
  contact: string;
  narrative: string;
  narrativeApproved: boolean;
  facts: FactWording[];
}
export interface Operation extends AssessmentScope {
  operationId: string;
  digest: string;
}
export interface HistoryItem {
  version: number;
  savedAt: string;
  operationId: string;
}
export interface PacketContext {
  postings: PostingChoice[];
  facts: Fact[];
  history: HistoryItem[];
}
export interface Paragraph {
  style: 'title' | 'heading' | 'body';
  text: string;
}
export interface Reviewed {
  draft: PacketDraft;
  source: EvidenceSource;
  facts: Fact[];
  reviewedAt: string;
  documents: { cv: Paragraph[]; letter: Paragraph[] };
}
export interface Preview {
  operation: Operation | null;
  questions: string[];
  reviewed: Reviewed;
}
export interface Saved {
  operation: Operation;
  version: number;
  savedAt: string;
  reviewed: Reviewed;
}
export type CapturedAttachments = { packet: Saved; attachments: { name: string; bytes: number; sha256: string }[] };
type Caller = (command: string, args: Record<string, unknown>) => Promise<unknown>;
const obj = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const time = (v: unknown) => typeof v === 'string' && v.includes('T') && Number.isFinite(Date.parse(v));
const version = (v: unknown): v is number => typeof v === 'number' && Number.isSafeInteger(v) && v > 0;
export function isPacketOperation(v: unknown, scope: AssessmentScope): v is Operation {
  return (
    obj(v) &&
    v.goalId === scope.goalId &&
    v.vacancyId === scope.vacancyId &&
    isGoalId(v.operationId) &&
    typeof v.digest === 'string' &&
    /^[a-f0-9]{64}$/u.test(v.digest)
  );
}
function factWords(v: unknown): v is FactWording {
  return (
    obj(v) &&
    isGoalId(v.id) &&
    isGoalId(v.revision) &&
    typeof v.cv === 'string' &&
    typeof v.letter === 'string' &&
    typeof v.wordingApproved === 'boolean'
  );
}
function reviewed(v: unknown, s: AssessmentScope): v is Reviewed {
  const paragraphs = (values: unknown) =>
    Array.isArray(values) &&
    values.every(
      (p) => obj(p) && ['title', 'heading', 'body'].includes(String(p.style)) && typeof p.text === 'string',
    );
  if (
    !obj(v) ||
    !validEvidenceSource(v.source, s) ||
    !time(v.reviewedAt) ||
    !obj(v.documents) ||
    !paragraphs(v.documents.cv) ||
    !paragraphs(v.documents.letter) ||
    !Array.isArray(v.facts) ||
    !v.facts.every((f) => !!parseFact(f)) ||
    !obj(v.draft)
  )
    return false;
  const d = v.draft;
  const picks = d.facts;
  return (
    validSelection(d.selection, s) &&
    d.selection.postingIndex === v.source.postingIndex &&
    (d.baseVersion === 0 || version(d.baseVersion)) &&
    typeof d.name === 'string' &&
    typeof d.contact === 'string' &&
    typeof d.narrative === 'string' &&
    typeof d.narrativeApproved === 'boolean' &&
    Array.isArray(picks) &&
    picks.every(factWords) &&
    picks.length === v.facts.length &&
    v.facts.every((f, i) => f.id === picks[i].id && f.revision === picks[i].revision)
  );
}
function sameDraft(a: PacketDraft, b: PacketDraft): boolean {
  return (
    a.selection.goalId === b.selection.goalId &&
    a.selection.vacancyId === b.selection.vacancyId &&
    a.selection.revision === b.selection.revision &&
    a.selection.postingIndex === b.selection.postingIndex &&
    a.baseVersion === b.baseVersion &&
    a.name === b.name &&
    a.contact === b.contact &&
    a.narrative === b.narrative &&
    a.narrativeApproved === b.narrativeApproved &&
    a.facts.length === b.facts.length &&
    a.facts.every((p, i) => {
      const q = b.facts[i];
      return (
        p.id === q.id &&
        p.revision === q.revision &&
        p.cv === q.cv &&
        p.letter === q.letter &&
        p.wordingApproved === q.wordingApproved
      );
    })
  );
}
function validSaved(v: unknown, scope: AssessmentScope, id: string): v is Saved {
  return (
    obj(v) &&
    isPacketOperation(v.operation, scope) &&
    v.operation.operationId === id &&
    version(v.version) &&
    time(v.savedAt) &&
    reviewed(v.reviewed, scope) &&
    v.version === v.reviewed.draft.baseVersion + 1
  );
}
const mismatch = () => new Error('packet_response_unavailable');

export async function readCapturedAttachments(value: Saved, call: Caller = invoke): Promise<CapturedAttachments> {
  if (!obj(value) || !obj(value.operation) || !validSaved(value, value.operation, value.operation.operationId)) throw mismatch();
  validateCapturedPacketRecord(value);
  const expected = structuredClone(value);
  const response = await call('get_captured_packet_attachments', { input: { operation: { ...expected.operation }, version: expected.version } });
  if (!validCapturedAttachmentReply(response) ||
      !validSaved(response.packet, expected.operation, expected.operation.operationId)) throw mismatch();
  validateCapturedPacketRecord(response.packet);
  if (!sameCapturedVersion(response.packet, expected)) throw mismatch();
  return structuredClone({ packet: response.packet, attachments: response.attachments });
}

export async function exportCapturedAttachments(review: CapturedAttachments, call: Caller = invoke): Promise<string> {
  if (!validCapturedAttachmentReply(review) || !obj(review.packet) || !obj(review.packet.operation) ||
      !validSaved(review.packet, review.packet.operation, review.packet.operation.operationId)) throw mismatch();
  validateCapturedPacketRecord(review.packet);
  const expected = structuredClone(review);
  const { operation, version } = expected.packet;
  // Do not share the comparison with the bridge across the async boundary.
  const input = structuredClone({ operation, version, attachments: expected.attachments });
  try {
    const response = await call('export_captured_packet_attachments', { input });
    return confirmedAttachmentFolder(response, expected);
  } catch {
    // A reply may be lost after publication. Never retry a write here.
    throw mismatch();
  }
}

export function sameCapturedAttachments(left: CapturedAttachments, right: CapturedAttachments): boolean {
  return sameCapturedVersion(left.packet, right.packet) && left.attachments.length === right.attachments.length &&
    left.attachments.every((file, index) => {
      const peer = right.attachments[index];
      return file.name === peer.name && file.bytes === peer.bytes && file.sha256 === peer.sha256;
    });
}

export function packetAdapter(call: Caller = invoke, expected?: ManualEvidenceExpectation) {
  function request(command: string, input: unknown) {
    return call(command, { input });
  }
  return {
    ...(expected ? { enteredJob: expected } : {}),
    ways: createWaysAdapter(call),
    attachments(value: Saved): Promise<CapturedAttachments> { return readCapturedAttachments(value, call); },
    exportAttachments(review: CapturedAttachments): Promise<string> { return exportCapturedAttachments(review, call); },
    async context(s: AssessmentScope): Promise<PacketContext> {
      const v = await request('get_packet_context', s);
      if (
        !obj(v) ||
        !Array.isArray(v.postings) ||
        !v.postings.length ||
        !v.postings.every(
          (p) =>
            obj(p) &&
            validSelection(p.selection, s) &&
            validEvidenceSource(p.source, s) && matchesManualEvidence(p.source, expected) &&
            p.source.postingIndex === p.selection.postingIndex,
        ) ||
        !Array.isArray(v.facts) ||
        !v.facts.every((f) => !!parseFact(f)) ||
        !Array.isArray(v.history) ||
        !v.history.every((h) => obj(h) && version(h.version) && isGoalId(h.operationId) && time(h.savedAt))
      )
        throw mismatch();
      const context = v as unknown as PacketContext;
      if (s.vacancyId.startsWith('browser:') || context.postings.some((posting) => posting.source.provider === 'Browser'))
        validateCapturedContext(s, context);
      return context;
    },
    async preview(input: PacketDraft): Promise<Preview> {
      const v = await request('preview_application_packet', input);
      if (
        !obj(v) ||
        !reviewed(v.reviewed, input.selection) || !matchesManualEvidence(v.reviewed.source, expected) ||
        !Array.isArray(v.questions) ||
        !v.questions.every((q) => typeof q === 'string') ||
        !(v.questions.length ? v.operation === null : isPacketOperation(v.operation, input.selection)) ||
        !sameDraft(v.reviewed.draft, input)
      )
        throw mismatch();
      return v as unknown as Preview;
    },
    async save(op: Operation): Promise<Saved> {
      const v = await request('save_application_packet', op);
      if (!validSaved(v, op, op.operationId) || !matchesManualEvidence(v.reviewed.source, expected) || v.operation.digest !== op.digest) throw mismatch();
      return v;
    },
    async check(op: Operation): Promise<Saved | null> {
      const v = await request('check_application_packet_save', op);
      if (v === null) return null;
      if (!validSaved(v, op, op.operationId) || !matchesManualEvidence(v.reviewed.source, expected) || v.operation.digest !== op.digest) throw mismatch();
      return v;
    },
    async closeUnfinished(op: Operation): Promise<Saved | null> {
      // Only a pending save for this entered job can be closed. The Browser
      // editor also has a recovery slot, but no authority to close a save.
      if (!isPacketOperation(op, op) || Object.keys(op).length !== 4 || !isGoalId(op.goalId) ||
        typeof op.vacancyId !== 'string' || !op.vacancyId.startsWith('manual:') ||
        !isGoalId(op.vacancyId.slice('manual:'.length)) ||
        (expected && (expected.listing.goalId !== op.goalId || 'manual:' + expected.listing.listingId !== op.vacancyId)))
        throw mismatch();
      const original = { ...op };
      const v = await request('close_unfinished_packet_save', { ...original });
      if (!obj(v) || Object.keys(v).length !== 2) throw mismatch();
      if (v.status === 'saved' && validSaved(v.version, original, original.operationId) &&
        matchesManualEvidence(v.version.reviewed.source, expected) && v.version.operation.digest === original.digest)
        return v.version;
      if (v.status === 'closed' && isPacketOperation(v.operation, original) && Object.keys(v.operation).length === 4 &&
        v.operation.operationId === original.operationId && v.operation.digest === original.digest) return null;
      throw mismatch();
    },
    async get(s: AssessmentScope, id: string): Promise<Saved | null> {
      const v = await request('get_application_packet', { ...s, operationId: id });
      if (v === null) return null;
      if (!validSaved(v, s, id) || !matchesManualEvidence(v.reviewed.source, expected)) throw mismatch();
      return v;
    },
    async export(s: AssessmentScope, id: string): Promise<{ cv: string; letter: string }> {
      const v = await request('export_application_packet', { ...s, operationId: id });
      if (!obj(v) || typeof v.cv !== 'string' || typeof v.letter !== 'string' || v.cv === v.letter)
        throw mismatch();
      return { cv: v.cv, letter: v.letter };
    },
  };
}
export type PacketApi = ReturnType<typeof packetAdapter>;
