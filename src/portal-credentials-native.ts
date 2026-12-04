import { invoke } from '@tauri-apps/api/core';

export type Decision = 'manual' | 'review' | 'delegable';
export const portalActions = {
  generate_candidate: 'Generate passwords',
  stage_candidate: 'Save a proposed password',
  fill_registration_password: 'Fill a registration password',
  activate_registration: 'Create a portal account',
  retain_for_sign_in: 'Keep the password for sign-in',
  fill_sign_in_password: 'Fill a sign-in password',
  activate_sign_in: 'Sign in',
  reconcile_registration: 'Check a registration outcome',
} as const;
export type PortalPolicy = Record<keyof typeof portalActions, Decision>;
export interface PortalIdentity {
  origin: string;
  realm: { kind: 'single' } | { kind: 'tenant'; key: string };
  account: string;
}
export interface PortalCredential {
  credentialRef: string;
  credentialRevision: number;
  identity: PortalIdentity;
  enabled: boolean;
  localStatus: 'unchecked' | 'present' | 'missing' | 'unavailable' | 'cleanup_pending';
  registrationStatus: 'none' | 'proposed' | 'pending' | 'confirmed' | 'uncertain';
  lastSignInStatus: 'unchecked' | 'confirmed' | 'refused' | 'uncertain';
  policy: PortalPolicy;
  writePending: boolean;
}
export interface PortalInventory {
  entries: PortalCredential[];
  nativeEntry: boolean;
  localPreparation: boolean;
  terminalEntry: boolean;
  nextCursor: string | null;
}
export interface PortalInventoryRequest {
  search?: string;
  cursor?: string | null;
  pageSize?: number;
}
export interface PreparationReview {
  reviewId: string;
  identity: PortalIdentity;
  policy: PortalPolicy;
  expiresInSeconds: number;
}

type Target = { credentialRef: string; expectedRevision: number };
type Mutation = Target & { mutationId: string };
export interface PortalCredentialService {
  list(input?: PortalInventoryRequest): Promise<PortalInventory>;
  check(input: Target): Promise<PortalCredential | null>;
  add(input: { identity: PortalIdentity; mutationId: string }): Promise<PortalCredential>;
  replace(input: Mutation): Promise<PortalCredential>;
  enable(input: Mutation & { enabled: boolean }): Promise<PortalCredential>;
  setPolicy(input: Mutation & { policy: PortalPolicy }): Promise<PortalCredential>;
  remove(input: Mutation): Promise<PortalCredential | null>;
  review(input: { identity: PortalIdentity; policy: PortalPolicy }): Promise<PreparationReview>;
  stage(input: { reviewId: string }): Promise<PortalCredential>;
}

export const decisions: ReadonlyArray<Decision> = ['manual', 'review', 'delegable'];
export function portalPolicy(decision: Decision): PortalPolicy {
  return Object.fromEntries(Object.keys(portalActions).map(action => [action, decision])) as PortalPolicy;
}

export function createNativePortalCredentialService(call: typeof invoke = invoke): PortalCredentialService {
  return {
    list: input => call('portal_credentials_list', { input }),
    check: input => call('portal_credentials_check', { input }),
    add: input => call('portal_credentials_add', { input }),
    replace: input => call('portal_credentials_replace', { input }),
    enable: input => call('portal_credentials_set_enabled', { input }),
    setPolicy: input => call('portal_credentials_set_policy', { input }),
    remove: input => call('portal_credentials_remove', { input }),
    review: input => call('portal_credentials_review_preparation', { input }),
    stage: input => call('portal_credentials_stage_registration', { input }),
  };
}
