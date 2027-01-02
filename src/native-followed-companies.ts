import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

export interface CompanySummary {
  company: string;
  name: string;
  officialDomain: string;
  qualifier: string | null;
}

export interface CompanySource extends Omit<CompanySummary, 'company'> {
  publisher: string;
  sourceUrl: string;
  finalUrl: string;
  observedAt: number;
  publisherDate: string | null;
  excerpt: string;
  channel: { destination: string; scope: string; instructions: string; excerpt: string } | null;
}

/** A list which cannot be read because a save stopped, and what can be done. */
export type StoppedShelf = { status: 'set_up_again'; newEntry: boolean }
  | { status: 'unfinished_first_follow' } | { status: 'unfinished_save' } | { status: 'unusable' };
export type CompanyShelf = { status: 'unavailable' } | { status: 'first_review' } | { status: 'empty' }
  | { status: 'available'; companies: CompanySummary[] } | StoppedShelf;
export type CompanyReview = { review: string; goal: string; firstUse: boolean; source: CompanySource };
export type CompanyFollowResult = { status: 'unconfirmed' }
  | { status: 'saved' | 'already_followed'; company: CompanySummary };
export type CompanyFollowCheck = CompanyFollowResult | { status: 'not_saved'; retry: string | null };
/** A submission which waited too long for its turn was not run. */
export type CompanyFollowAttempt = CompanyFollowCheck | { status: 'busy' };
export type CompanyHistory = { history: CompanySource[]; more: string | null };
const sourceCheckStatuses = ['unchanged', 'changed', 'unavailable', 'wrong_publisher', 'unconfirmed'] as const;
export type CompanySourceCheck = { status: typeof sourceCheckStatuses[number] };
const sourceWebsiteStatuses = ['handed_off', 'browser_error', 'stale', 'unconfirmed'] as const;
export type CompanySourceWebsite = { status: typeof sourceWebsiteStatuses[number] };
const checkStatuses = ['confirmed', 'unchanged', 'changed', 'unavailable', 'wrong_publisher'] as const;
export type CompanyDetails = CompanyHistory & {
  company: CompanySummary;
  evidence: string;
  reason: string;
  original: CompanySource;
  current: CompanySource;
  checkStatus: typeof checkStatuses[number];
};

const nativeDeadlineMs = 15_000;
// Allow the complete connector deadline and time to rejoin and verify the
// native store after that read. A timeout never dispatches a second check.
const officialCheckDeadlineMs = 20_000;
const unconfirmed: CompanyFollowResult = { status: 'unconfirmed' };
const summaryKeys = ['name', 'officialDomain', 'qualifier'] as const;
const historyKeys = ['history', 'more'] as const;

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function exact(value: Record<string, unknown>, keys: readonly string[]): boolean {
  return Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

export function companyText(value: unknown, limit: number): value is string {
  return typeof value === 'string' && value.trim().length > 0 && !value.includes('\0')
    && new TextEncoder().encode(value).length <= limit;
}

export function officialPageUrl(value: unknown): value is string {
  if (!companyText(value, 4096) || value.trim() !== value || /\s/.test(value)) return false;
  try {
    const url = new URL(value);
    return url.protocol === 'https:' && !!url.hostname && !url.username && !url.password;
  } catch {
    return false;
  }
}

function label(value: Record<string, unknown>) {
  return companyText(value.name, 256)
    && typeof value.officialDomain === 'string' && value.officialDomain.length <= 253
    && /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)*[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(value.officialDomain)
    && (value.qualifier === null || companyText(value.qualifier, 256));
}

function summary(value: unknown): value is CompanySummary {
  return record(value) && exact(value, ['company', ...summaryKeys]) && isGoalId(value.company) && label(value);
}

function channel(value: unknown): boolean {
  return value === null || (record(value) && exact(value, ['destination', 'scope', 'instructions', 'excerpt'])
    && companyText(value.destination, 4096) && companyText(value.scope, 1024)
    && companyText(value.instructions, 16384) && companyText(value.excerpt, 16384));
}

export function companySource(value: unknown): value is CompanySource {
  return record(value) && exact(value, [...summaryKeys, 'publisher', 'sourceUrl', 'finalUrl',
    'observedAt', 'publisherDate', 'excerpt', 'channel'])
    && label(value) && companyText(value.publisher, 256)
    && officialPageUrl(value.sourceUrl) && officialPageUrl(value.finalUrl)
    && typeof value.observedAt === 'number' && Number.isSafeInteger(value.observedAt) && value.observedAt >= 0
    && Number.isFinite(new Date(value.observedAt * 1000).getTime())
    && (value.publisherDate === null || companyText(value.publisherDate, 128))
    && companyText(value.excerpt, 16384) && channel(value.channel);
}

function shelf(value: unknown): value is CompanyShelf {
  if (!record(value)) return false;
  if (value.status === 'unavailable' || value.status === 'first_review' || value.status === 'empty'
    || value.status === 'unfinished_first_follow' || value.status === 'unfinished_save'
    || value.status === 'unusable') {
    return exact(value, ['status']);
  }
  if (value.status === 'set_up_again') {
    return exact(value, ['status', 'newEntry']) && typeof value.newEntry === 'boolean';
  }
  if (value.status !== 'available' || !exact(value, ['status', 'companies']) || !Array.isArray(value.companies)
    || value.companies.length === 0 || value.companies.length > 200 || !value.companies.every(summary)) return false;
  return new Set(value.companies.map(company => company.company)).size === value.companies.length
    && new Set(value.companies.map(company => JSON.stringify([company.name, company.officialDomain, company.qualifier]))).size
      === value.companies.length;
}

function review(value: unknown): value is CompanyReview {
  return record(value) && exact(value, ['review', 'goal', 'firstUse', 'source'])
    && isGoalId(value.review) && typeof value.goal === 'string' && typeof value.firstUse === 'boolean' && companySource(value.source);
}

function outcome(value: unknown): value is CompanyFollowResult {
  return record(value) && (value.status === 'unconfirmed' && exact(value, ['status'])
    || (value.status === 'saved' || value.status === 'already_followed')
      && exact(value, ['status', 'company']) && summary(value.company));
}

/** A submission may say that nothing was saved, but never offers a retry. */
function submission(value: unknown): value is CompanyFollowCheck {
  return outcome(value) || (followCheck(value) && value.status === 'not_saved' && value.retry === null);
}

function followCheck(value: unknown): value is CompanyFollowCheck {
  return outcome(value) || (record(value) && value.status === 'not_saved' && exact(value, ['status', 'retry'])
    && (value.retry === null || canonicalCompanyHandle(value.retry)));
}

function historyFields(value: Record<string, unknown>): boolean {
  return Array.isArray(value.history) && value.history.length <= 20 && value.history.every(companySource)
    && (value.more === null || isGoalId(value.more));
}

function history(value: unknown): value is CompanyHistory {
  return record(value) && exact(value, historyKeys) && historyFields(value);
}

export function canonicalCompanyHandle(value: unknown): value is string {
  return typeof value === 'string' && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(value)
    && value !== '00000000-0000-0000-0000-000000000000';
}

function sourceCheckOutcome(value: unknown): value is CompanySourceCheck {
  return record(value) && exact(value, ['status']) && sourceCheckStatuses.some(status => status === value.status);
}

function sourceWebsiteOutcome(value: unknown): value is CompanySourceWebsite {
  return record(value) && exact(value, ['status']) && sourceWebsiteStatuses.some(status => status === value.status);
}

function details(value: unknown): value is CompanyDetails {
  return record(value) && exact(value, ['company', 'evidence', 'reason', 'original', 'current', 'checkStatus', ...historyKeys])
    && summary(value.company) && canonicalCompanyHandle(value.evidence) && companyText(value.reason, 4096) && companySource(value.original) && companySource(value.current)
    && checkStatuses.some(status => status === value.checkStatus) && historyFields(value);
}

export function createFollowedCompaniesNative(
  child: SavedGoalFeatureEntry<'followed_companies'>, call: Invoke = invoke, onOwnerLoss?: () => void,
  officialCompanyChecks = false, officialCompanyWebsites = false, openApplications = false,
) {
  function request<T>(
    command: string, input: Record<string, unknown>, accept: (value: unknown) => value is T,
    deadline = nativeDeadlineMs, releaseLate?: (value: T) => void,
    admits?: () => boolean,
  ) {
    return child.useCurrent(async entry => {
      if (admits && !admits()) return null;
      const response = call(command, { input: { entry, ...input } });
      try {
        const value = await waitForNativeResponse(response, deadline);
        return accept(value) ? value : null;
      } catch (error) {
        if (releaseLate) void response.then(value => {
          if (accept(value)) releaseLate(value);
        }, () => {});
        throw error;
      }
    }).catch((error: unknown) => {
      // A lost response keeps the original Check. Only a confirmed native
      // withdrawal closes all private content in the still-current child.
      if (error === 'stale_parent') onOwnerLoss?.();
      throw error;
    });
  }

  async function retireEvidence(company: string, evidence: string) {
    if (!officialCompanyChecks && !officialCompanyWebsites && !openApplications) return;
    try {
      await request('retire_company_evidence', { company, evidence }, (value): value is null => value === null);
    } catch { /* The owning Direct entry can already have retired the evidence. */ }
  }

  async function check<T extends CompanyFollowCheck>(
    command: string, input: Record<string, unknown>, accept: (value: unknown) => value is T,
  ): Promise<T | CompanyFollowResult> {
    try { return await request(command, input, accept) ?? unconfirmed; }
    catch { return unconfirmed; }
  }

  async function submitFollow(input: Record<string, unknown>): Promise<CompanyFollowAttempt> {
    try { return await request('submit_company_follow', input, submission) ?? unconfirmed; }
    catch (error) { return error === 'busy' ? { status: 'busy' } : unconfirmed; }
  }

  return {
    officialCompanyChecks,
    officialCompanyWebsites,
    readShelf: () => request('read_followed_companies_shelf', {}, shelf),
    /** One set up or finish of a stopped save. True when its turn did not come, so nothing ran.
     * Any other answer, or none, is settled by reading the list again. */
    async recover(action: 'set-up' | 'finish'): Promise<boolean> {
      const command = action === 'set-up' ? 'set_up_followed_companies_again' : 'finish_followed_companies_save';
      try {
        await request(command, {}, (value): value is null => value === null);
      } catch (error) {
        return error === 'busy';
      }
      return false;
    },
    review: (url: string) => request('review_company_source', { url }, review),
    retire: async (reviewId: string) => {
      try { await request('retire_company_review', { review: reviewId }, (value): value is null => value === null); }
      catch { /* The owning Direct entry can already have retired the review. */ }
    },
    submit: (reviewId: string, reason: string) => submitFollow({ review: reviewId, reason }),
    retry(reviewId: string, reason: string, retry: string): Promise<CompanyFollowAttempt> {
      return canonicalCompanyHandle(retry)
        ? submitFollow({ review: reviewId, reason, retry })
        : Promise.resolve(unconfirmed);
    },
    checkReview: (reviewId: string) => check('check_company_follow', { review: reviewId }, followCheck),
    async read(company: string) {
      const result = await request('read_followed_company', { company }, details, nativeDeadlineMs, late => {
        if (late.company.company === company) void retireEvidence(company, late.evidence);
      });
      return result?.company.company === company ? result : null;
    },
    async history(company: string, after: string) {
      const result = await request('read_followed_company_history', { company, after }, history);
      return result?.more !== after ? result : null;
    },
    checkSaved: (company: string) => check('check_saved_company_follow', { company }, outcome),
    async checkOfficialSource(company: string, evidence: string, admits: () => boolean): Promise<CompanySourceCheck> {
      if (!officialCompanyChecks) return { status: 'unconfirmed' };
      try {
        return await request('check_company_official_source', { company, evidence }, sourceCheckOutcome,
          officialCheckDeadlineMs, undefined, admits) ?? { status: 'unconfirmed' };
      } catch {
        return { status: 'unconfirmed' };
      }
    },
    async openSourceWebsite(company: string, evidence: string, admits: () => boolean): Promise<CompanySourceWebsite> {
      if (!officialCompanyWebsites || !isGoalId(company) || !canonicalCompanyHandle(evidence)) return { status: 'unconfirmed' };
      try {
        return await request('open_company_source_website', { company, evidence }, sourceWebsiteOutcome,
          nativeDeadlineMs, undefined, admits) ?? { status: 'unconfirmed' };
      } catch {
        return { status: 'unconfirmed' };
      }
    },
    retireEvidence,
  };
}

export type FollowedCompaniesNative = ReturnType<typeof createFollowedCompaniesNative>;
