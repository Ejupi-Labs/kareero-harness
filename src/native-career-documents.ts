import { invoke } from '@tauri-apps/api/core';
import { createCareerDocuments, type DocumentService, type SavedDocument } from './career-documents';
import { createNativeHistoryDraftStaging } from './native-history-draft-staging';

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
type Options = { onBack: () => void; announce?: (message: string) => void; call?: Call; enableHistoryKindRevision?: boolean };
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);

/** Read-only until native picker and coordinator are registered by the app owner. */
export function createNativeCareerDocuments(options: Options) {
  const call: Call = options.call ?? invoke;
  const service: DocumentService = {
    async list(before) {
      try {
        const value = await call('list_career_documents', { input: { before } });
        if (!object(value) || !Array.isArray(value.documents) || !(value.nextBefore === null || typeof value.nextBefore === 'string')) return { outcome: 'unavailable' };
        return { outcome: 'available', documents: value.documents as SavedDocument[], nextBefore: value.nextBefore };
      } catch { return { outcome: 'unavailable' }; }
    },
    async choose() { return { outcome: 'unavailable' }; },
    async import() { return { outcome: 'unavailable' }; },
    async checkImport(request) {
      try {
        const value = await call('check_career_document_import', { input: { operationId: request.operationId, token: request.token, contentDigest: request.contentDigest } });
        if (!object(value) || value.outcome !== 'saved' || !object(value.document)) return { outcome: 'unavailable' };
        return { outcome: 'saved', document: value.document as SavedDocument };
      } catch { return { outcome: 'unavailable' }; }
    },
  };
  const documents = createCareerDocuments({ service, onBack: options.onBack, announce: options.announce, allowSelection: false });
  const history = createNativeHistoryDraftStaging({ call, announce: options.announce, enableKindRevision: options.enableHistoryKindRevision });
  let host: HTMLElement | null = null, documentsHost: HTMLElement | null = null, historyHost: HTMLElement | null = null, disposed = false;
  function release() {
    documents.unmount(); history.unmount();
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
