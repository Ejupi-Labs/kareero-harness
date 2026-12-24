import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse } from './local-goals';

export interface BrowserObservation {
  title: string;
  employer: string | null;
  excerpt: string | null;
  observedAt: string;
  schemaVersion: 1 | 2;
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

const leverOrigin = 'https://jobs.lever.co';
const leverKind = 'lever-posting';
const leverAddress = /^https:\/\/jobs\.lever\.co\/[A-Za-z0-9][A-Za-z0-9_-]{0,79}\/([a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12})$/;
const nilPostingId = '00000000-0000-0000-0000-000000000000';

function leverPostingId(address: string): string | undefined {
  const match = leverAddress.exec(address);
  return match && match[0] === address && match[1] !== nilPostingId ? match[1] : undefined;
}

function exactKeys(value: Record<string, unknown>, fields: string[]) {
  const keys = Object.keys(value);
  return keys.length === fields.length && keys.every(key => fields.includes(key));
}

function validLeverTitle(title: string): boolean {
  return title.length > 0 && title.length <= 200 && title.trim() === title && !title.includes('  ')
    && !/[\p{Cc}\p{Cs}\u061c\u200e-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/u.test(title)
    && !/(?! )\p{White_Space}/u.test(title);
}

function validLeverInstant(value: string): boolean {
  if (value.length !== 24 || value.startsWith('0000') || !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/.test(value)) return false;
  const instant = new Date(value);
  return Number.isFinite(instant.getTime()) && instant.toISOString() === value;
}

export function validBrowserListing(value: unknown): value is BrowserListing {
  if (!record(value) || !isGoalId(value.commitReceiptId) || !isGoalId(value.operationId)
      || value.commitReceiptId.length !== 36 || value.operationId.length !== 36
      || typeof value.payloadSha256 !== 'string' || value.payloadSha256.length !== 64
      || !/^[a-f0-9]{64}$/.test(value.payloadSha256)) return false;
  const p = value.payload;
  if (!record(p) || typeof p.title !== 'string' || p.title.trim() === ''
    || (p.employer !== null && typeof p.employer !== 'string') || (p.excerpt !== null && typeof p.excerpt !== 'string')
    || typeof p.observedAt !== 'string' || !Number.isFinite(Date.parse(p.observedAt))
    || !record(p.source)) return false;

  const source = p.source;
  if (typeof source.originalUrl !== 'string' || typeof source.kind !== 'string'
    || typeof source.origin !== 'string' || typeof source.listingId !== 'string') return false;
  const postingId = leverPostingId(source.originalUrl);
  if (p.schemaVersion === 1) {
    // Keep the earlier renderer contract, including generic source labels, while
    // preventing public Lever observations from being interpreted as version 1.
    return source.kind !== leverKind && source.origin !== leverOrigin && postingId === undefined;
  }
  return p.schemaVersion === 2
    && exactKeys(value, ['commitReceiptId', 'operationId', 'payloadSha256', 'payload'])
    && exactKeys(p, ['employer', 'excerpt', 'observedAt', 'schemaVersion', 'source', 'title'])
    && exactKeys(source, ['kind', 'listingId', 'origin', 'originalUrl'])
    && p.employer === null && p.excerpt === null && validLeverTitle(p.title) && validLeverInstant(p.observedAt)
    && source.kind === leverKind && source.origin === leverOrigin && postingId === source.listingId
    && new TextEncoder().encode(JSON.stringify(p)).length <= 16 * 1024;
}

export function browserSourceLabel(observation: BrowserObservation): string {
  if (observation.schemaVersion === 2) return 'Lever public posting';
  return observation.source.kind === 'odoo-recruitment' ? 'Odoo recruitment' : observation.source.kind;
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
      if (!validBrowserListing(item)) throw new Error('Invalid browser listing');
      const { operationId, commitReceiptId, payloadSha256 } = item;
      const result = await call('assign_browser_listing', { input: { operationId, commitReceiptId, payloadSha256, goalId } });
      if (result !== null) throw new Error('Assignment response unavailable');
    },
  };
}

export type BrowserInbox = ReturnType<typeof createBrowserInbox>;
