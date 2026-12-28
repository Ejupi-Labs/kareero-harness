import { isGoalId } from './local-goals';

export interface ApprovedApplicationReview {
  attemptId: string;
  previewId: string;
  goalTitle?: string;
  versionNumber?: number | null;
  goalId: string;
  vacancyId: string;
  packetVersion: string;
  role: string;
  source: string;
  observedAt: string;
  destination: string;
  destinationId: string;
  payloadSha256: string;
  requiresCheckpoint: boolean;
  form: { name: string; replyAddress: string; message: string };
  documents: { filename: string; sha256: string; paragraphs: string[] }[];
}

const object = (v: unknown): v is Record<string, unknown> =>
  !!v && typeof v === 'object' && !Array.isArray(v);
const digest = (v: unknown) => typeof v === 'string' && /^[a-f0-9]{64}$/.test(v);

export function isApplicationPreview(v: unknown): v is ApprovedApplicationReview {
  return (
    object(v) &&
    isGoalId(v.attemptId) &&
    isGoalId(v.previewId) &&
    isGoalId(v.goalId) &&
    isGoalId(v.packetVersion) &&
    isGoalId(v.destinationId) &&
    typeof v.vacancyId === 'string' &&
    digest(v.payloadSha256) &&
    (v.goalTitle === undefined || typeof v.goalTitle === 'string') &&
    (v.versionNumber == null || (Number.isSafeInteger(v.versionNumber) && Number(v.versionNumber) > 0)) &&
    typeof v.requiresCheckpoint === 'boolean' &&
    typeof v.destination === 'string' &&
    /^https:\/\/127\.0\.0\.1:[0-9]+\/applications$/.test(v.destination) &&
    ['role', 'source', 'observedAt'].every((k) => typeof v[k] === 'string') &&
    object(v.form) &&
    typeof v.form.name === 'string' &&
    typeof v.form.replyAddress === 'string' &&
    typeof v.form.message === 'string' &&
    Array.isArray(v.documents) &&
    v.documents.length === 2 &&
    v.documents.every(
      (d, i) =>
        object(d) &&
        d.filename === ['CV.docx', 'Cover letter.docx'][i] &&
        digest(d.sha256) &&
        Array.isArray(d.paragraphs) &&
        d.paragraphs.every((t) => typeof t === 'string'),
    )
  );
}

const immutable = ['attemptId', 'previewId', 'goalId', 'vacancyId', 'packetVersion', 'role', 'source',
  'observedAt', 'destination', 'destinationId', 'payloadSha256'] as const;

function fields(value: object, required: readonly string[], optional: string[] = []) {
  return required.every(key => Object.hasOwn(value, key)) &&
    Reflect.ownKeys(value).every(key => {
      const field = Object.getOwnPropertyDescriptor(value, key);
      return typeof key === 'string' && (required.includes(key) || optional.includes(key)) &&
        field?.enumerable && 'value' in field && field.value !== undefined;
    });
}

function dense(rows: unknown[]) {
  if (Reflect.ownKeys(rows).length !== rows.length + 1) return false;
  for (let index = 0; index < rows.length; index++) {
    const field = Object.getOwnPropertyDescriptor(rows, index);
    if (!field?.enumerable || !('value' in field)) return false;
  }
  return true;
}

// build_review counts Unicode scalar values and allows line breaks in the message.
function originalForm({ name, replyAddress, message }: ApprovedApplicationReview['form']) {
  return !/[\p{Cc}\p{Cs}]/u.test(name) && [...name].length <= 160 &&
    !/[\p{Cc}\p{Cs}]/u.test(replyAddress) && [...replyAddress].length <= 320 &&
    !/[\u0000\p{Cs}]/u.test(message) && [...message].length <= 4000;
}

// The attempt records its original observations. The goal can have been
// renamed, and an older approval can lack the optional display metadata.
export function matchesOriginalApproval(value: unknown, attempt: Pick<ApprovedApplicationReview, typeof immutable[number]>):
  value is ApprovedApplicationReview {
  return isApplicationPreview(value) &&
    fields(value, [...immutable, 'requiresCheckpoint', 'form', 'documents'], ['goalTitle', 'versionNumber']) &&
    immutable.every(key => value[key] === attempt[key]) &&
    (value.versionNumber == null || value.versionNumber <= 0xffff_ffff) &&
    fields(value.form, ['name', 'replyAddress', 'message']) && originalForm(value.form) &&
    dense(value.documents) && value.documents.every(document =>
      fields(document, ['filename', 'sha256', 'paragraphs']) && dense(document.paragraphs));
}
