import { invoke } from '@tauri-apps/api/core';
import { parseConnectionStatuses, type NativeConnectionStatus } from './local-connection-status';

export type ProviderRoute = {kind: 'api_key'; model: string} |
  {kind: 'local_server'; port: number; model: string} |
  {kind: 'copilot_subscription'; model: string};
export type ConnectionAction =
  | {kind: 'configure'; route: ProviderRoute}
  | {kind: 'gmail'; clientId: string; useNativeClientSecret: boolean}
  | {kind: 'disconnect'; id: string; generation: string; connectionKind: 'provider' | 'gmail'}
  | {kind: 'revoke'; id: string; generation: string}
  | {kind: 'legacy'};
export type ActionOutcome = 'configured' | 'connected' | 'disconnected' | 'revoked' | 'revocation_unconfirmed' |
  'cancelled' | 'expired' | 'refused' | 'unsupported' | 'unavailable' | 'connection_changed' | 'busy' | 'prepared' | 'not_started' |
  'revoked_left_in_store' | 'revocation_unconfirmed_left_in_store' | NewConnectionFailure;
/** Why a new OpenAI or Gmail connection was not made, where the native side can tell. */
export type NewConnectionFailure = 'store_missing' | 'store_locked' | 'store_timeout' | 'not_stored' |
  'secret_unusable' | 'entry_unavailable' | 'no_browser' | 'client_refused' | 'google_unreachable' | 'left_in_store';
/** Where a secret is typed here: a window Kareero opens, only the terminal helper, or nowhere. */
export type SecretEntry = 'window' | 'terminal' | 'unavailable';
export type ActionResult = {requestId: string; outcome: ActionOutcome; connection: NativeConnectionStatus | null};
/** `waiting` is a Google sign-in which waits for Google's answer, so it can be stopped. */
export type ActionRead = {state: 'pending' | 'waiting' | 'unknown'; result: null} | {state: 'settled'; result: ActionResult};
export type MarkerRead = {state: 'none'; requestId: null; result: null} | {state: 'pending' | 'waiting' | 'unknown'; requestId: string; result: null} | {state: 'settled'; requestId: string; result: ActionResult} | {state: 'unavailable'; requestId: null; result: null};
export type ReportedModel = {id: string; label: string; source: 'reported'};
export type SavedLocalModelCheck =
  | {status: 'stale' | 'unavailable' | 'needs_model' | 'incompatible'}
  | {status: 'evidence_missing'; reason: 'profile_incomplete' | 'owner_unverified'};
export type ModelRead = {outcome: 'available' | 'refused' | 'unsupported' | 'unavailable'; models: ReportedModel[]};
type Invoke = (command: string, args?: {input: object}) => Promise<unknown>;

const uuid = (value: string) => /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value);
const exact = (value: unknown, keys: string[]): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value) && Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
export const validPort = (port: number) => Number.isSafeInteger(port) && port > 0 && port <= 65535;
export const validModel = (model: string, copilot = false) => model.length > 0 && model.length <= 128 && !model.startsWith('-') && !/^sk-[A-Za-z0-9_-]{20,}$/i.test(model) && /^[A-Za-z0-9_.:/-]+$/.test(model) && (!copilot || (!/[:/]/.test(model) && !/^(auto|fusion)$/i.test(model)));
export const validGoogleClientId = (value: string) => value.length <= 256 && /^[A-Za-z0-9.-]+\.apps\.googleusercontent\.com$/.test(value);
const outcomes: readonly string[] = ['configured', 'connected', 'disconnected', 'revoked', 'revocation_unconfirmed', 'cancelled', 'expired', 'refused', 'unsupported', 'unavailable', 'connection_changed', 'busy', 'prepared', 'not_started',
  'store_missing', 'store_locked', 'store_timeout', 'not_stored', 'secret_unusable', 'entry_unavailable', 'no_browser', 'client_refused', 'google_unreachable', 'left_in_store',
  'revoked_left_in_store', 'revocation_unconfirmed_left_in_store'];

function parseResult(value: unknown, requestId: string): ActionResult | null {
  if (!exact(value, ['requestId', 'outcome', 'connection']) || value.requestId !== requestId || typeof value.outcome !== 'string' || !outcomes.includes(value.outcome)) return null;
  const entries = value.connection === null ? null : parseConnectionStatuses([value.connection]);
  if (value.connection !== null && (!entries || entries.length !== 1)) return null;
  return {requestId, outcome: value.outcome as ActionOutcome, connection: entries?.[0] ?? null};
}

function actionInput(requestId: string, action: ConnectionAction): {command: string; input: object} | null {
  if (!uuid(requestId)) return null;
  if (action.kind === 'configure') {
    const r = action.route;
    if (!validModel(r.model, r.kind === 'copilot_subscription') || (r.kind === 'local_server' && !validPort(r.port))) return null;
    return {command: 'configure_provider_connection', input: {requestId, route: r}};
  }
  if (action.kind === 'gmail') {
    if (!validGoogleClientId(action.clientId) || typeof action.useNativeClientSecret !== 'boolean') return null;
    return {command: 'connect_gmail_account', input: {requestId, clientId: action.clientId, useNativeClientSecret: action.useNativeClientSecret}};
  }
  if (action.kind === 'legacy') return {command:'prepare_provider_legacy_reconnection', input:{requestId}};
  if (!uuid(action.id) || !uuid(action.generation)) return null;
  return action.kind === 'disconnect'
    ? {command: 'disconnect_provider_connection', input: {requestId, id: action.id, generation: action.generation, kind: action.connectionKind}}
    : {command: 'revoke_google_grant', input: {requestId, id: action.id, generation: action.generation}};
}

export function createNativeConnectionActions(call: Invoke = (command, args) => invoke(command, args)) {
  const marker = (value: unknown): MarkerRead => {
    const unavailable: MarkerRead = {state:'unavailable',requestId:null,result:null};
    if (!exact(value, ['requestId','state','result'])) return unavailable;
    if (value.state === 'none' && value.requestId === null && value.result === null) return {state:'none',requestId:null,result:null};
    if (typeof value.requestId !== 'string' || !uuid(value.requestId)) return unavailable;
    if ((value.state === 'pending' || value.state === 'waiting' || value.state === 'unknown') && value.result === null) return {state:value.state,requestId:value.requestId,result:null};
    const result = value.state === 'settled' ? parseResult(value.result,value.requestId) : null;
    return result ? {state:'settled',requestId:value.requestId,result} : unavailable;
  };
  return {
    async act(requestId: string, action: ConnectionAction): Promise<ActionResult | null> {
      const request = actionInput(requestId, action);
      if (!request) return null;
      try { return parseResult(await call(request.command, {input: request.input}), requestId); } catch { return null; }
    },
    async check(requestId: string): Promise<ActionRead> {
      if (!uuid(requestId)) return {state: 'unknown', result: null};
      try {
        const answer = await call('read_provider_connection_action', {input: {requestId}});
        if (!exact(answer, ['requestId', 'state', 'result']) || answer.requestId !== requestId) return {state: 'unknown', result: null};
        if ((answer.state === 'pending' || answer.state === 'waiting' || answer.state === 'unknown') && answer.result === null) return {state: answer.state, result: null};
        const result = answer.state === 'settled' ? parseResult(answer.result, requestId) : null;
        return result ? {state: 'settled', result} : {state: 'unknown', result: null};
      } catch { return {state: 'unknown', result: null}; }
    },
    async latest(): Promise<MarkerRead> {
      try { return marker(await call('read_provider_connection_action', {input:{requestId:null}})); }
      catch { return {state:'unavailable',requestId:null,result:null}; }
    },
    /** Fixed for a build. Reads no password store. Null when the answer cannot be read. */
    async secretEntry(): Promise<SecretEntry | null> {
      try {
        const answer = await call('get_secret_entry');
        if (!exact(answer, ['nativeEntry', 'terminalEntry']) || typeof answer.nativeEntry !== 'boolean' || typeof answer.terminalEntry !== 'boolean') return null;
        return answer.nativeEntry ? 'window' : answer.terminalEntry ? 'terminal' : 'unavailable';
      } catch { return null; }
    },
    /** Ends a wait for Google. The stopped request still reports its own result. */
    async stopSignIn(requestId: string): Promise<'stopping' | 'not_waiting' | 'unconfirmed'> {
      if (!uuid(requestId)) return 'unconfirmed';
      try {
        const answer = await call('stop_gmail_sign_in', {input: {requestId}});
        if (!exact(answer, ['requestId', 'stopped']) || answer.requestId !== requestId || typeof answer.stopped !== 'boolean') return 'unconfirmed';
        return answer.stopped ? 'stopping' : 'not_waiting';
      } catch { return 'unconfirmed'; }
    },
    /** Whether a connection stopped while it was saved may have left an entry. False when unread. */
    async unusedEntry(): Promise<boolean> {
      try { return await call('has_unused_password_entry') === true; }
      catch { return false; }
    },
    async catalog(): Promise<'currentOrAbsent' | 'legacyReconnectionRequired' | 'unavailable'> {
      try { const result = await call('get_provider_catalog_state'); return result === 'currentOrAbsent' || result === 'legacyReconnectionRequired' ? result : 'unavailable'; }
      catch { return 'unavailable'; }
    },
    async acknowledge(requestId: string): Promise<boolean> {
      if (!uuid(requestId)) return false;
      try { return marker(await call('acknowledge_provider_connection_action', {input:{requestId}})).state === 'none'; }
      catch { return false; }
    },
    async checkSavedLocalModel(connectionId: string, generation: string): Promise<SavedLocalModelCheck> {
      const unavailable: SavedLocalModelCheck = {status: 'unavailable'};
      if (typeof connectionId !== 'string' || typeof generation !== 'string' || !uuid(connectionId) || !uuid(generation)) return unavailable;
      try {
        const answer = await call('check_saved_local_model', {input: {version: 1, connectionId, generation}});
        if (!answer || typeof answer !== 'object' || Array.isArray(answer)) return unavailable;
        const row = answer as Record<string, unknown>;
        const keys = Reflect.ownKeys(row);
        const expected = row.status === 'evidence_missing'
          ? ['version', 'connectionId', 'generation', 'status', 'reason']
          : ['version', 'connectionId', 'generation', 'status'];
        if (keys.length !== expected.length || !expected.every(key => Object.hasOwn(row, key)) ||
            row.version !== 1 || row.connectionId !== connectionId || row.generation !== generation) return unavailable;
        if (row.status === 'evidence_missing') {
          return row.reason === 'profile_incomplete' || row.reason === 'owner_unverified'
            ? {status: 'evidence_missing', reason: row.reason} : unavailable;
        }
        return row.status === 'stale' || row.status === 'unavailable' || row.status === 'needs_model' || row.status === 'incompatible'
          ? {status: row.status} : unavailable;
      } catch { return unavailable; }
    },
    async models(route: {kind: 'local_server'; port: number} | {kind: 'copilot_subscription'}): Promise<ModelRead> {
      const unavailable: ModelRead = {outcome: 'unavailable', models: []};
      if (route.kind === 'local_server' && !validPort(route.port)) return unavailable;
      try {
        const answer = await call('list_provider_models', {input: route});
        if (!exact(answer, ['outcome', 'models']) || typeof answer.outcome !== 'string' || !['available', 'refused', 'unsupported', 'unavailable'].includes(answer.outcome) || !Array.isArray(answer.models) || answer.models.length > 128) return unavailable;
        const seen = new Set<string>(); const models: ReportedModel[] = [];
        for (const model of answer.models) {
          if (!exact(model, ['id', 'label', 'source']) || typeof model.id !== 'string' || !validModel(model.id, route.kind === 'copilot_subscription') || typeof model.label !== 'string' || !model.label.length || model.label.length > 128 || /[\u0000-\u001f\u007f-\u009f]/.test(model.label) || model.source !== 'reported' || seen.has(model.id)) return unavailable;
          seen.add(model.id); models.push({id: model.id, label: model.label, source: 'reported'});
        }
        if (answer.outcome !== 'available' && models.length) return unavailable;
        return {outcome: answer.outcome as ModelRead['outcome'], models};
      } catch { return unavailable; }
    },
  };
}
