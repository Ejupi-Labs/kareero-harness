import { invoke } from '@tauri-apps/api/core';
import { createCampaignPacket, type CampaignPacketService, type PacketContext, type PacketReceipt } from './campaign-document-packet';
import type { SavedDocument } from './career-documents';
import { createNativeCampaignReviewedMaterial } from './native-campaign-reviewed-material';
import type { PacketPublication } from './campaign-packet-row';
import { observeReviewText } from './review-text-interaction';

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
type Options = { context: PacketContext; onBack: () => void; onReviewEmail?: (packet: PacketReceipt) => void; onReviewDelivery?: (packet: PacketReceipt) => void; announce?: (message: string) => void; call?: Call; publication?: PacketPublication; checkPrepareMaterial?: () => Promise<boolean> };
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const receipt = (value: unknown): value is PacketReceipt => object(value) && object(value.operation) && object(value.binding);

/** Native bodies require registration by the app owner; the controller rechecks every receipt and scope. */
export function createNativeCampaignPacket(options: Options) {
  const call: Call = options.call ?? invoke;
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
      catch { return { outcome: 'unavailable' }; }
    },
    async present(operation) {
      try { const value = await call('present_campaign_document_packet', { input: { operation } }); return receipt(value) ? { outcome: 'available', value } : { outcome: 'unavailable' }; }
      catch { return { outcome: 'unavailable' }; }
    },
    async save(operation) {
      try { const value = await call('save_campaign_document_packet', { input: { operation } }); return receipt(value) ? { outcome: 'available', value } : { outcome: 'unavailable' }; }
      catch { return { outcome: 'unavailable' }; }
    },
    async check(operation) {
      try {
        const value = await call('check_campaign_document_packet', { input: { operation } });
        if (!object(value)) return { outcome: 'unavailable' };
        if (value.outcome === 'not_observed' && value.receipt === null) return { outcome: 'not_observed' };
        if (value.outcome === 'observed' && receipt(value.receipt)) return { outcome: 'observed', value: value.receipt };
        return { outcome: 'unavailable' };
      } catch { return { outcome: 'unavailable' }; }
    },
  };
  let host: HTMLElement | null = null, disposed = false;
  let preparing = false, mounted = 0;
  let packetText: ReturnType<typeof observeReviewText> | undefined;
  let material: ReturnType<typeof createNativeCampaignReviewedMaterial> | null = null;
  function showPacket(target: HTMLElement, focus?: string) {
    packetText?.dispose();
    packetText = options.checkPrepareMaterial ? observeReviewText(target) : undefined;
    packet.mount(target, focus);
  }
  const packet = createCampaignPacket({ context: options.context, service, onBack: options.onBack,
    async onPrepareMaterial(refuse) {
      if (!host || disposed || material || preparing) return;
      if (options.checkPrepareMaterial) {
        const origin = mounted;
        const document = host.ownerDocument;
        const initialFocus = document.activeElement;
        const entry = host.querySelector('[data-packet-focus="prepare-material"]');
        const laterTextInteraction = packetText?.checkpoint();
        preparing = true;
        const current = await options.checkPrepareMaterial().catch(() => false);
        preparing = false;
        if (!host || disposed || mounted !== origin || !entry?.isConnected ||
            !document.hasFocus() || document.activeElement !== initialFocus || laterTextInteraction?.()) return;
        if (!current) {
          refuse('This saved Panta vacancy has changed or cannot be checked. Return to the shortlist or open Document review history.');
          return;
        }
      }
      packetText?.dispose();
      packetText = undefined;
      packet.unmount();
      material = createNativeCampaignReviewedMaterial({ context: options.context, publication: options.publication,
        checkDraftEntry: options.checkPrepareMaterial, call: (command, args) => call(command, args ?? {}), announce: options.announce, onBack() {
        material?.dispose(); material = null; if (host && !disposed) showPacket(host, 'prepare-material');
      } });
      material.mount(host);
    },
    onReviewEmail: options.onReviewEmail, onReviewDelivery: options.onReviewDelivery, announce: options.announce });
  return {
    mount(target: HTMLElement) { if (disposed) return; mounted++; host = target; if (material) material.mount(target); else showPacket(target); },
    unmount() { mounted++; packetText?.dispose(); packetText = undefined; if (material) material.unmount(); else packet.unmount(); host = null; },
    dispose() { if (disposed) return; disposed = true; packetText?.dispose(); material?.dispose(); packet.dispose(); host = null; },
  };
}
