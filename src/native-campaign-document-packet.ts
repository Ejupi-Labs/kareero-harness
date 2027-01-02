import type { ContactAccess } from './document-contact-notices';
import { isLaterVersion } from './document-lines';
import { createWaysAdapter } from './application-ways';
import type { GraphicalFileReference } from './campaign-cv-graphical-action';
import { invoke } from '@tauri-apps/api/core';
import { createCampaignPacket, type CampaignPacketService, type PacketContext, type PacketReceipt } from './campaign-document-packet';
import type { SavedDocument } from './career-documents';
import { waitForNativeResponse } from './local-goals';
import { createNativeCampaignReviewedMaterial } from './native-campaign-reviewed-material';
import { createNativeSavedPacketCvService, exactSavedPacketValue } from './native-saved-campaign-packet-cv';
import { createNativeSavedPacketLetters } from './saved-campaign-packet-letters';
import type { LetterHistoryAnchor } from './campaign-reviewed-material';
import type { PacketPublication } from './campaign-packet-row';
import { watchPantaEntryPress } from './panta-document-entry-press';
import type { OpenCareerProfile, AppStatusPublication } from './campaign-cv-wording-editor';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import type { WritingPreferenceAccess } from './writing-preference-view-contract';

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
type Options = WritingPreferenceAccess & { cvDraftWorkspace?: CvDraftWorkspace; correctSource?: OpenCareerProfile; context: PacketContext; goalTitle?: string; onBack: () => void; onLetterHistory?: (anchor: LetterHistoryAnchor) => void; onGraphicalHistory?: (file: GraphicalFileReference) => void; onReviewEmail?: (packet: PacketReceipt) => void; onReviewDelivery?: (packet: PacketReceipt) => void; onImportCv?: (returned: () => void) => void; contactDetails?: ContactAccess; announce?: (message: string) => void; appStatus?: HTMLElement; appStatusPublication?: () => AppStatusPublication | undefined; call?: Call; publication?: PacketPublication; letterPublication?: PacketPublication; checkPrepareMaterial?: () => Promise<boolean> };
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const receipt = (value: unknown): value is PacketReceipt => object(value) && object(value.operation) && object(value.binding);

/** Native bodies require registration by the app owner; the controller rechecks every receipt and scope. */
export function createNativeCampaignPacket(options: Options) {
  const call: Call = options.call ?? invoke;
  const packetContext = structuredClone(options.context);
  const service: CampaignPacketService = {
    async documents(before) {
      try {
        const value = await call('list_career_documents', { input: { before } });
        if (!object(value) || !Array.isArray(value.documents) || !(value.nextBefore === null || typeof value.nextBefore === 'string')) return { outcome: 'unavailable' };
        return { outcome: 'available', value: { documents: value.documents as SavedDocument[], nextBefore: value.nextBefore } };
      } catch { return { outcome: 'unavailable' }; }
    },
    async list(goalId, before) {
      try {
        const value = await call('list_campaign_document_packets', { input: { goalId, before } });
        if (!object(value) || !Array.isArray(value.packets) || !(value.nextBefore === null || typeof value.nextBefore === 'string')) return { outcome: 'unavailable' };
        return { outcome: 'available', value: { packets: value.packets as PacketReceipt[], nextBefore: value.nextBefore } };
      } catch { return { outcome: 'unavailable' }; }
    },
    async review(context, members) {
      try { const value = await call('review_campaign_document_packet', { input: { ...context, members } }); return receipt(value) ? { outcome: 'available', value } : { outcome: 'unavailable' }; }
      catch (reason) { return isLaterVersion(reason) ? { outcome: 'unavailable', later: true } : { outcome: 'unavailable' }; }
    },
    async present(operation) {
      try { const value = await call('present_campaign_document_packet', { input: { operation } }); return receipt(value) ? { outcome: 'available', value } : { outcome: 'unavailable' }; }
      catch (reason) { return isLaterVersion(reason) ? { outcome: 'unavailable', later: true } : { outcome: 'unavailable' }; }
    },
    async save(operation) {
      try { const value = await call('save_campaign_document_packet', { input: { operation } }); return receipt(value) ? { outcome: 'available', value } : { outcome: 'unavailable' }; }
      catch (reason) { return isLaterVersion(reason) ? { outcome: 'unavailable', later: true } : { outcome: 'unavailable' }; }
    },
    async check(operation) {
      try {
        const value = await call('check_campaign_document_packet', { input: { operation } });
        if (!object(value)) return { outcome: 'unavailable' };
        if (value.outcome === 'not_observed' && value.receipt === null) return { outcome: 'not_observed' };
        if (value.outcome === 'observed' && receipt(value.receipt)) return { outcome: 'observed', value: value.receipt };
        return { outcome: 'unavailable' };
      } catch (reason) { return isLaterVersion(reason) ? { outcome: 'unavailable', later: true } : { outcome: 'unavailable' }; }
    },
  };
  let host: HTMLElement | null = null, disposed = false;
  let preparing: (() => boolean) | undefined;
  let press: ReturnType<typeof watchPantaEntryPress> | undefined;
  let material: ReturnType<typeof createNativeCampaignReviewedMaterial> | null = null;
  const packet = createCampaignPacket({ context: options.context, service, savedCv: createNativeSavedPacketCvService(call),
    ways: createWaysAdapter(call),
    files: operation => waitForNativeResponse(call('describe_campaign_packet_files', { input: { operation } }), 15_000),
    contactDetails: options.contactDetails,
    savedLetters: createNativeSavedPacketLetters((command, args) => call(command, args ?? {})), onBack: options.onBack,
    async onPrepareMaterial(refuse, currentEntry) {
      if (!host || disposed || material || preparing?.()) return;
      if (options.checkPrepareMaterial) {
        preparing = currentEntry;
        let current: boolean;
        try { current = await options.checkPrepareMaterial() === true; }
        catch { current = false; }
        // A retired lookup may finish during a new visit's check.
        if (preparing !== currentEntry) return;
        preparing = undefined;
        if (!currentEntry()) return;
        if (!current) {
          refuse('This saved Panta vacancy has changed or cannot be checked. Return to the shortlist or open Document review history.');
          return;
        }
      }
      packet.unmount();
      const next = createNativeCampaignReviewedMaterial({
        context: options.context, goalTitle: options.goalTitle, publication: options.publication, letterPublication: options.letterPublication,
        writingPreferences: options.writingPreferences, onWritingCareerProfile: options.onWritingCareerProfile,
        contactDetails: options.contactDetails,
        checkDraftEntry: options.checkPrepareMaterial, onLetterHistory: options.onLetterHistory,
        onGraphicalHistory: options.onGraphicalHistory && (file => {
          if (!disposed && host && material === next && file.goalId === options.context.selection.goalId) options.onGraphicalHistory?.(file);
        }),
        cvDraftWorkspace: options.cvDraftWorkspace, correctSource: options.correctSource,
        call: (command, args) => call(command, args ?? {}), announce: options.announce, appStatus: options.appStatus, appStatusPublication: options.appStatusPublication,
        async onLocateSavedFile(file, current) {
          const owner = host;
          const location = structuredClone(file);
          const ownsReceipt = () => !disposed && material === next && host === owner && current() &&
            exactSavedPacketValue(options.context, packetContext) &&
            exactSavedPacketValue(location.context, packetContext);
          if (!owner || !ownsReceipt()) return false;
          if (options.checkPrepareMaterial) {
            // The retained Panta opportunity may have changed during preparation.
            try {
              if (await options.checkPrepareMaterial() !== true || !ownsReceipt()) return false;
            } catch { return false; }
          }
          material = null;
          next.dispose();
          packet.mount(owner, 'library', press?.continues, location);
          return true;
        },
        onBack() {
          if (material !== next || !host || disposed) return;
          material = null;
          next.dispose();
          packet.mount(host, 'prepare-material', press?.continues);
        },
      });
      material = next;
      next.mount(host);
    },
    onReviewEmail: options.onReviewEmail, onReviewDelivery: options.onReviewDelivery, onImportCv: options.onImportCv, announce: options.announce });
  return {
    mount(target: HTMLElement) {
      if (disposed) return;
      if (host && material) material.unmount();
      preparing = undefined; host = target;
      press?.dispose();
      press = watchPantaEntryPress(target, !!options.checkPrepareMaterial && !!packetContext.pantaContextId);
      if (material) material.mount(target); else packet.mount(target, 'heading', press?.continues);
    },
    unmount() {
      preparing = undefined;
      press?.dispose(); press = undefined;
      if (material) material.unmount(); else packet.unmount();
      host = null;
    },
    dispose() {
      if (disposed) return;
      disposed = true; preparing = undefined;
      press?.dispose(); press = undefined;
      material?.dispose(); packet.dispose(); host = null;
    },
  };
}
