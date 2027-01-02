import { invoke } from '@tauri-apps/api/core';
import { isLaterVersion } from './document-lines';
import { createCareerDocuments, type DocumentService, type InspectedDocument, type ListedDocument, type SavedDocument } from './career-documents';
import { documentOriginDetails } from './career-document-origin';
import { createNativeHistoryDraftStaging } from './native-history-draft-staging';

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
type Options = { onBack: () => void; announce?: (message: string) => void; call?: Call; enableHistoryKindRevision?: boolean };
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);

/** Uses the native main-window chooser; no local path reaches the renderer. */
export function createNativeCareerDocuments(options: Options) {
  const call: Call = options.call ?? invoke;
  let releaseSelection: Promise<boolean> = Promise.resolve(true);
  const service: DocumentService = {
    async list(before) {
      try {
        const value = await call('list_career_documents', { input: { before } });
        if (!object(value) || !Array.isArray(value.documents) || !(value.nextBefore === null || typeof value.nextBefore === 'string')) return { outcome: 'unavailable' };
        return { outcome: 'available', documents: value.documents as ListedDocument[], nextBefore: value.nextBefore };
      } catch { return { outcome: 'unavailable' }; }
    },
    async readOrigin(document) {
      try {
        if (document.origin !== 'generated' || document.format !== 'docx') return null;
        const value = await call('read_campaign_material_origin', { input: { fileVersionId: document.fileVersionId, contentDigest: document.contentDigest } });
        return documentOriginDetails(value, document);
      } catch (reason) { return isLaterVersion(reason) ? 'later_version' : null; }
    },
    async choose() {
      try {
        if (!await releaseSelection) return { outcome: 'unavailable' };
        const value = await call('choose_career_document', {});
        if (!object(value)) return { outcome: 'unavailable' };
        if (value.outcome === 'inspected' && object(value.document)) return { outcome: 'inspected', document: value.document as InspectedDocument };
        if (value.outcome === 'cancelled_or_unavailable') return { outcome: 'cancelled_or_unavailable' };
        if (value.outcome === 'unsupported') return { outcome: 'unsupported' };
        return { outcome: 'unavailable' };
      } catch { return { outcome: 'unavailable' }; }
    },
    async import(request) {
      try {
        const value = await call('import_career_document', { input: request });
        return object(value) ? { outcome: 'saved', document: value as SavedDocument } : { outcome: 'unavailable' };
      } catch (error) { return object(error) && error.code === 'document_conflict' ? { outcome: 'conflict' } : { outcome: 'unavailable' }; }
    },
    async checkImport(request) {
      try {
        const value = await call('check_career_document_import', { input: { operationId: request.operationId, token: request.token, contentDigest: request.contentDigest } });
        if (object(value) && value.outcome === 'not_observed' && value.document === null) return { outcome: 'absent' };
        if (!object(value) || value.outcome !== 'saved' || !object(value.document)) return { outcome: 'unavailable' };
        return { outcome: 'saved', document: value.document as SavedDocument };
      } catch { return { outcome: 'unavailable' }; }
    },
  };
  const documents = createCareerDocuments({ service, onBack: options.onBack, announce: options.announce });
  const history = createNativeHistoryDraftStaging({ call, announce: options.announce, enableKindRevision: options.enableHistoryKindRevision });
  let host: HTMLElement | null = null, documentsHost: HTMLElement | null = null, historyHost: HTMLElement | null = null, disposed = false;
  function release() {
    if (!host) return;
    documents.unmount(); history.unmount();
    releaseSelection = releaseSelection.then(async () => { try { await call('abandon_career_document_selection', {}); return true; } catch { return false; } });
    if (documentsHost?.parentElement === host) documentsHost?.remove();
    if (historyHost?.parentElement === host) historyHost?.remove();
    host = null; documentsHost = null; historyHost = null;
  }
  return {
    mount(target: HTMLElement) {
      if (disposed) return; if (host) release(); host = target;
      const docsSlot = target.ownerDocument.createElement('div'), historySlot = target.ownerDocument.createElement('div');
      documentsHost = docsSlot; historyHost = historySlot;
      target.replaceChildren(docsSlot, historySlot); documents.mount(docsSlot); history.mount(historySlot);
    },
    unmount() { release(); },
    dispose() { if (disposed) return; release(); disposed = true; documents.dispose(); history.dispose(); },
  };
}
