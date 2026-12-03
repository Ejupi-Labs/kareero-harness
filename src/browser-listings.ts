import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse } from './local-goals';

export interface BrowserObservation {
  title: string;
  employer: string | null;
  excerpt: string | null;
  observedAt: string;
  schemaVersion: 1;
  source: { origin: string; kind: string; originalUrl: string; listingId: string };
}
export interface BrowserListing {
  commitReceiptId: string;
  operationId: string;
  payloadSha256: string;
  payload: BrowserObservation;
}

export function sameListing(a: BrowserListing, b: BrowserListing): boolean {
  return a.operationId === b.operationId && a.commitReceiptId === b.commitReceiptId && a.payloadSha256 === b.payloadSha256;
}

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}
export function validBrowserListing(value: unknown): value is BrowserListing {
  if (!record(value) || !isGoalId(value.commitReceiptId) || !isGoalId(value.operationId)
      || typeof value.payloadSha256 !== 'string' || !/^[a-f0-9]{64}$/.test(value.payloadSha256)) return false;
  const p = value.payload;
  return record(p) && p.schemaVersion === 1 && typeof p.title === 'string' && p.title.trim() !== ''
    && (p.employer === null || typeof p.employer === 'string') && (p.excerpt === null || typeof p.excerpt === 'string')
    && typeof p.observedAt === 'string' && Number.isFinite(Date.parse(p.observedAt))
    && record(p.source) && typeof p.source.originalUrl === 'string' && typeof p.source.kind === 'string'
    && typeof p.source.origin === 'string' && typeof p.source.listingId === 'string';
}
export function browserAssessmentId(item:BrowserListing):string {
  return ['browser',item.commitReceiptId,item.operationId,item.payloadSha256].join(':');
}

export function createBrowserInbox(invokeNative: (name: string, args?: Record<string, unknown>) => Promise<unknown> = invoke, timeoutMs = 10_000) {
  const call = (name: string, args?: Record<string, unknown>) => waitForNativeResponse(invokeNative(name, args), timeoutMs);
  return {
    async pending(): Promise<BrowserListing | null> {
      const result = await call('get_pending_browser_listing');
      if (result === null || validBrowserListing(result)) return result;
      throw new Error('Unreadable pending listing');
    },
    async forGoal(goalId: string): Promise<BrowserListing[]> {
      if (!isGoalId(goalId)) throw new Error('Invalid goal');
      const result = await call('get_goal_browser_listings', { goalId });
      if (!Array.isArray(result) || !result.every(validBrowserListing)) throw new Error('Unreadable linked listings');
      return result;
    },
    async assign(item: BrowserListing, goalId: string): Promise<void> {
      if (!isGoalId(goalId)) throw new Error('Invalid goal');
      const { operationId, commitReceiptId, payloadSha256 } = item;
      const result = await call('assign_browser_listing', { input: { operationId, commitReceiptId, payloadSha256, goalId } });
      if (result !== null) throw new Error('Assignment response unavailable');
    },
  };
}

export type BrowserInbox = ReturnType<typeof createBrowserInbox>;
