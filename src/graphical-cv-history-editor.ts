import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { bindingForReview, exactOperation, sameValue, validDraftSaveHistory, validDraftView,
  type CvDraftWorkspace, type DraftView, type OrderRevision } from './campaign-cv-draft';
import { isLaterVersion, sameContactDetails } from './document-lines';
import { matches, validLayoutPreview, type CvLayout } from './campaign-cv-layout';
import { validGraphicalReview, type GraphicalReview } from './campaign-cv-graphical-file';
import type { GraphicalFileReference } from './campaign-cv-graphical-action';
import { validHistoricalMaterial, type MaterialOperation, type MaterialReview } from './campaign-reviewed-material';
import { validDocument } from './campaign-material-document';
import { createNativeCvDraftService, readMaterialPage } from './native-campaign-reviewed-material';
import { createProfileAdapter } from './local-profile-facts';
import { SavedCvReceipts } from './saved-cv-receipt';
import { newGoalId, type Invoke } from './local-goals';

type Options = {
  review: GraphicalReview;
  call: Invoke;
  workspace?: CvDraftWorkspace;
  active: () => boolean;
  onBack: () => void;
  onGraphicalHistory?: (file: GraphicalFileReference) => void;
} & Pick<Parameters<typeof mountCampaignCvDraft>[1], 'announce' | 'appStatus' | 'appStatusPublication' | 'correctSource' | 'contactDetails'>;
const automatic: CvLayout = { profile: 'two_columns_v1', widths: 'equal', startNext: null };

function compatibleHead(view: DraftView, frozen: GraphicalReview): boolean {
  const revision = frozen.composition.revision;
  const known: { operation: MaterialOperation; ordinal?: number }[] = [{ operation: view.root, ordinal: 1 }];
  function remember(row: OrderRevision) {
    known.push({ operation: row.operation, ordinal: row.ordinal });
    if (row.parent) known.push({ operation: row.parent, ordinal: row.ordinal - 1 });
  }
  remember(view.head);
  if (view.previous) remember(view.previous);
  for (const { request, outcome } of view.requests.saves) {
    if (request.requestId === frozen.operation.operationId) return false;
    known.push({ operation: request.parent });
    if (request.intent.kind === 'restore') known.push({ operation: request.intent.revision });
    if (outcome.state === 'committed' || outcome.state === 'unchanged') remember(outcome.revision);
  }
  for (const block of view.review.draft.sectionMembership?.omitted ?? []) known.push({ operation: block.capturedFrom });
  if (known.some(item => item.operation.operationId === frozen.operation.operationId ||
      (item.operation.operationId === revision.operationId && !exactOperation(item.operation, revision)))) return false;
  if (exactOperation(view.head.operation, revision)) return matches(view.review.draft.paragraphs, frozen.paragraphs) &&
    sameContactDetails(view.review.draft, frozen);

  const earlier = known.find(item => exactOperation(item.operation, revision) && item.ordinal !== undefined);
  if (earlier?.ordinal !== undefined) return earlier.ordinal < view.head.ordinal;
  // The exact native anchored read establishes membership of a historical
  // revision. It cannot fit a position already occupied by another revision.
  const occupied = new Set(known.flatMap(({ ordinal }) => ordinal !== undefined && ordinal < view.head.ordinal ? [ordinal] : []));
  return occupied.size < view.head.ordinal - 1;
}

function bounded<T>(task: Promise<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('unavailable')), 10_000);
    task.then(value => { clearTimeout(timer); resolve(value); }, reason => { clearTimeout(timer); reject(reason); });
  });
}

/** `later` says that only a newer version of Kareero opens the current CV. */
export async function resumeGraphicalDraft(host: HTMLElement, options: Options): Promise<{ dispose(): void } | 'later' | null> {
  const parent = host.parentElement;
  const active = () => options.active() && host.isConnected && host.parentElement === parent && host.hidden && !host.hasChildNodes();
  let editor: ReturnType<typeof mountCampaignCvDraft> | undefined;
  let revealed = false, disposed = false;
  try {
    if (!active()) return null;
    const frozen = structuredClone(options.review), { binding, root, revision } = frozen.composition;
    const context = binding.scope.context, goalId = context.selection.goalId;
    if (!validGraphicalReview(frozen, goalId) || !matches(options.review, frozen)) return null;
    const service = createNativeCvDraftService(options.call);
    const reviewIsValid = (value: MaterialReview) => value?.draft?.request?.kind === 'cv' &&
      validHistoricalMaterial(value, goalId) && sameValue(bindingForReview(value), binding.scope);

    // Resolve the original revision through its own retained draft, asking the
    // native reader for the current head of that same typed source.
    const current = await service.read(structuredClone(context), binding.draftId, structuredClone(revision));
    if (!active() || !matches(options.review, frozen)) return null;
    if (!current.ok) return isLaterVersion(current.reason) ? 'later' : null;
    if (!current.value) return null;
    const view = structuredClone(current.value);
    if (!matches(current.value, view) || !matches(view.binding, binding) || !exactOperation(view.root, root) ||
        !validDraftView(view, context, reviewIsValid, binding) || !validDraftSaveHistory(view, view.requests.saves) ||
        !compatibleHead(view, frozen)) return null;

    // Unlike the retained history read, this passive operation also checks
    // current live evidence, sources, exact lineage and unsettled draft work.
    // It is only an entry check and is never presented as a file review.
    const proof = await service.previewLayout?.(view, { ...automatic });
    if (!active() || !matches(options.review, frozen) || !proof) return null;
    if (!proof.ok) return isLaterVersion(proof.reason) ? 'later' : null;
    if (!validLayoutPreview(proof.value, view, automatic)) return null;

    const profile = createProfileAdapter(options.call);
    host.hidden = false; revealed = true;
    editor = mountCampaignCvDraft(host, {
      initial: view, focusOnMount: true, service, makeId: newGoalId, workspace: options.workspace,
      announce: options.announce, appStatus: options.appStatus, appStatusPublication: options.appStatusPublication,
      correctSource: options.correctSource, contactDetails: options.contactDetails,
      reviewIsValid, documentIsValid: validDocument, receipts: new SavedCvReceipts(goalId, options.call),
      async readEarlierSection(operation) {
        const page = await bounded(readMaterialPage(options.call, goalId, null, operation.operationId));
        if (page.outcome !== 'available' || page.value.nextBefore !== null || page.value.reviews.length !== 1) return;
        const value = page.value.reviews[0];
        return exactOperation(value.operation, operation) && reviewIsValid(value) ? value : undefined;
      },
      async verifyRestoreSources(original) {
        const current = await profile.list();
        if (!current.ok || disposed) return false;
        const byId = new Map(current.value.map(fact => [fact.id, fact]));
        return byId.size === current.value.length && original.draft.facts.every(fact => sameValue(byId.get(fact.id), fact));
      },
      backLabel: 'Back to document review history',
      onGraphicalHistory: options.onGraphicalHistory,
      onBack() { if (!disposed) options.onBack(); },
    });
    return { dispose() {
      if (disposed) return;
      disposed = true;
      service.graphicalFile?.retire();
      editor?.dispose();
    } };
  } catch {
    if (revealed) {
      editor?.dispose();
      host.replaceChildren(); host.hidden = true;
    }
    return null;
  }
}
