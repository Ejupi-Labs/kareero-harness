import { invoke } from '@tauri-apps/api/core';
import { trimUnicodeWhitespace } from './unicode-whitespace';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';

export type ListingDraft = { title: string; url: string; employer: string; excerpt: string };
export type ListingFields = {
  title: string;
  url: string;
  employer: string | null;
  excerpt: string | null;
};
export type ManualListingInput = ListingFields & { listingId: string };
export type ManualListing = ManualListingInput & { enteredAt: string; goalId: string | null };
export type ManualListingPage = { listings: ManualListing[]; nextAfterListingId: string | null };
export type PendingListingAction =
  | { kind: 'save'; input: ManualListingInput }
  | { kind: 'link'; listing: ManualListing; goalId: string };

const controls = /[\p{Cc}\p{Cs}]/u;
const lineBreak = /[\p{Zl}\p{Zp}]/u;
const length = (text: string) => [...text].length;
const trimListingText = (text: string) => trimUnicodeWhitespace(text, 'trim-bom');

export function validPostingUrl(value: string) {
  if (length(value) > 2048 || controls.test(value) || /[\p{White_Space}\uFEFF\\]/u.test(value)) return false;
  const authority = /^https?:\/\/([^/?#]+)/i.exec(value)?.[1];
  if (!authority || authority.includes('@')) return false;
  try {
    const url = new URL(value);
    return !!url.hostname && !url.username && !url.password;
  } catch {
    return false;
  }
}

export function reviewListing(draft: ListingDraft):
  | { fields: ListingFields }
  | { field: keyof ListingDraft; message: string } {
  const title = trimListingText(draft.title);
  const url = trimListingText(draft.url);
  const employer = trimListingText(draft.employer);
  const excerpt = trimListingText(draft.excerpt);
  if (!title || length(title) > 200 || controls.test(title) || lineBreak.test(title))
    return { field: 'title', message: 'Enter a title on one line, up to 200 characters.' };
  if (controls.test(draft.url) || !validPostingUrl(url))
    return { field: 'url', message: 'Enter a full HTTP or HTTPS posting URL without credentials or spaces.' };
  if (length(employer) > 200 || controls.test(employer) || lineBreak.test(employer))
    return { field: 'employer', message: 'Use one line, up to 200 characters, for the employer.' };
  if (length(excerpt) > 4000 || controls.test(excerpt.replace(/[\n\t]/g, '')))
    return { field: 'excerpt', message: 'Use up to 4,000 characters for the excerpt and remove control characters.' };
  return { fields: { title, url, employer: employer || null, excerpt: excerpt || null } };
}

function exact(value: unknown, keys: string[]): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value)
    && Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

const inputKeys = ['listingId', 'title', 'url', 'employer', 'excerpt'];

export function sameListingInput(a: ManualListingInput, b: ManualListingInput) {
  return a.listingId === b.listingId && a.title === b.title && a.url === b.url
    && a.employer === b.employer && a.excerpt === b.excerpt;
}

export function sameManualObservation(a: ManualListing, b: ManualListing) {
  return sameListingInput(a, b) && a.enteredAt === b.enteredAt;
}

function canonicalInput(value: Record<string, unknown>): value is Record<string, unknown> & ManualListingInput {
  const { listingId, title, url, employer, excerpt } = value;
  if (!isGoalId(listingId) || typeof title !== 'string' || typeof url !== 'string'
    || (employer !== null && typeof employer !== 'string') || (excerpt !== null && typeof excerpt !== 'string'))
    return false;
  const checked = reviewListing({ title, url, employer: employer ?? '', excerpt: excerpt ?? '' });
  return 'fields' in checked && sameListingInput({ listingId, ...checked.fields }, { listingId, title, url, employer, excerpt });
}

export function isManualListing(value: unknown): value is ManualListing {
  return exact(value, [...inputKeys, 'enteredAt', 'goalId']) && canonicalInput(value)
    && validEnteredAt(value.enteredAt) && (value.goalId === null || isGoalId(value.goalId));
}

function validEnteredAt(value: unknown): value is string {
  if (typeof value !== 'string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?Z$/.test(value))
    return false;
  const parsed = new Date(value);
  return Number.isFinite(parsed.valueOf()) && parsed.toISOString().slice(0, 19) === value.slice(0, 19);
}

export function isPendingListingAction(value: unknown): value is PendingListingAction {
  if (exact(value, ['kind', 'input']) && value.kind === 'save')
    return exact(value.input, inputKeys) && canonicalInput(value.input);
  return exact(value, ['kind', 'listing', 'goalId']) && value.kind === 'link'
    && isManualListing(value.listing) && value.listing.goalId === null && isGoalId(value.goalId);
}

export function createManualListings(call: Invoke = invoke, timeoutMs = 10_000) {
  const request = (command: string, args: Record<string, unknown>) => waitForNativeResponse(call(command, args), timeoutMs);
  const validRecord = (value: unknown) => {
    if (!isManualListing(value)) throw new Error('Unconfirmed listing');
    return value;
  };
  return {
    async save(input: ManualListingInput) {
      const listing = validRecord(await request('save_manual_listing', { input }));
      if (!sameListingInput(listing, input)) throw new Error('Unconfirmed listing');
      return listing;
    },
    async link(listing: ManualListing, goalId: string) {
      const result = validRecord(await request('link_manual_listing', { input: { listing, goalId } }));
      if (!sameManualObservation(result, listing) || result.goalId !== goalId) throw new Error('Unconfirmed link');
      return result;
    },
    async check(listingId: string) {
      const value = await request('get_manual_listing', { listingId });
      if (value === null) return null;
      const listing = validRecord(value);
      if (listing.listingId !== listingId) throw new Error('Unconfirmed listing');
      return listing;
    },
    async list(goalId: string | null, afterListingId: string | null): Promise<ManualListingPage> {
      const value = goalId === null
        ? await request('list_unassigned_manual_listings', { afterListingId })
        : await request('list_goal_manual_listings', { goalId, afterListingId });
      if (!exact(value, ['listings', 'nextAfterListingId']) || !Array.isArray(value.listings)
        || !value.listings.every((item: unknown) => isManualListing(item) && item.goalId === goalId)
        || new Set(value.listings.map(item => item.listingId)).size !== value.listings.length
        || value.listings.some(item => item.listingId === afterListingId)
        || (value.nextAfterListingId !== null && (!isGoalId(value.nextAfterListingId)
          || value.listings.at(-1)?.listingId !== value.nextAfterListingId)))
        throw new Error('Listings unavailable');
      return { listings: value.listings, nextAfterListingId: value.nextAfterListingId };
    },
  };
}

export type ManualListings = ReturnType<typeof createManualListings>;
