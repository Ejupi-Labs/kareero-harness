import { invoke } from '@tauri-apps/api/core';

/** Public status projection from the native connection core. No secrets or writes. */
export type NativeConnectionKind = 'officialCli' | 'apiKey' | 'localServer' | 'gmailSend';
export type NativeConnectionState = 'notConfigured' | 'ready' | 'authorizationRequired' | 'unavailable' | 'vaultLocked' | 'unsupported' | 'revocationUnconfirmed';
export interface NativeConnectionStatus {
  id: string;
  generation: string;
  kind: NativeConnectionKind;
  state: NativeConnectionState;
  model: string | null;
  endpoint: string | null;
  credentialPresent: boolean | null;
  accountLabel: string | null;
}
export type NativeConnectionRead = {ok: true; connections: NativeConnectionStatus[]} | {ok: false; reason: 'unavailable'};

const kinds: readonly string[] = ['officialCli', 'apiKey', 'localServer', 'gmailSend'];
const states: readonly string[] = ['notConfigured', 'ready', 'authorizationRequired', 'unavailable', 'vaultLocked', 'unsupported', 'revocationUnconfirmed'];
const fields = ['id', 'generation', 'kind', 'state', 'model', 'endpoint', 'credentialPresent', 'accountLabel'];
const uuid = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value);
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const modelName = (value: unknown): value is string => typeof value === 'string' && value.length > 0 && value.length <= 128 && !value.startsWith('-') && !/^sk-[a-zA-Z0-9_-]{20,}$/i.test(value) && /^[a-zA-Z0-9_.:/-]+$/.test(value);
function account(value: unknown): value is string {
  if (typeof value !== 'string' || value.length > 254 || !/^[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]{1,64}@[a-zA-Z0-9.-]+$/.test(value)) return false;
  return value.split('@').every(part => !part.startsWith('.') && !part.endsWith('.') && !part.includes('..'));
}
function loopback(value: unknown): value is string {
  if (typeof value !== 'string') return false;
  const found = /^http:\/\/127\.0\.0\.1:([1-9][0-9]{0,4})$/.exec(value);
  return !!found && Number(found[1]) <= 65535;
}
export function parseConnectionStatuses(value: unknown): NativeConnectionStatus[] | null {
  if (!Array.isArray(value) || value.length > 64) return null;
  const seen = new Set<string>(), result: NativeConnectionStatus[] = [];
  for (const row of value) {
    if (!object(row) || Object.keys(row).length !== fields.length || !fields.every(field => Object.hasOwn(row, field)) ||
      !uuid(row.id) || !uuid(row.generation) || seen.has(row.id) || typeof row.kind !== 'string' || !kinds.includes(row.kind) ||
      typeof row.state !== 'string' || !states.includes(row.state) || (row.credentialPresent !== null && typeof row.credentialPresent !== 'boolean')) return null;
    if (row.kind === 'gmailSend') {
      if (row.model !== null || row.endpoint !== null || !account(row.accountLabel)) return null;
    } else {
      if (!modelName(row.model) || row.accountLabel !== null || (row.kind === 'localServer' ? !loopback(row.endpoint) : row.endpoint !== null)) return null;
    }
    seen.add(row.id);
    result.push({id: row.id, generation: row.generation, kind: row.kind as NativeConnectionKind,
      state: row.state as NativeConnectionState, model: row.model as string | null, endpoint: row.endpoint as string | null,
      credentialPresent: row.credentialPresent as boolean | null, accountLabel: row.accountLabel as string | null});
  }
  return result;
}

/** Bind only to a verified read-only native command. No command name is assumed. */
export function createConnectionStatusReader(listConnections: () => Promise<unknown>, timeoutMs = 10_000) {
  return {
    async read(): Promise<NativeConnectionRead> {
      if (!Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 120_000) return {ok: false, reason: 'unavailable'};
      let timer: ReturnType<typeof setTimeout> | undefined;
      try {
        const deadline = new Promise<null>(resolve => { timer = setTimeout(() => resolve(null), timeoutMs); });
        const value = await Promise.race([Promise.resolve().then(listConnections), deadline]);
        const connections = parseConnectionStatuses(value);
        return connections ? {ok: true, connections} : {ok: false, reason: 'unavailable'};
      } catch {
        return {ok: false, reason: 'unavailable'};
      } finally { if (timer) clearTimeout(timer); }
    },
  };
}

/** The registered main-window command accepts no arguments and returns no secrets. */
export function createNativeConnectionStatusReader(call: (command: string) => Promise<unknown> = command => invoke(command), timeoutMs = 10_000) {
  return createConnectionStatusReader(() => call('list_provider_connections'), timeoutMs);
}

/** `ready` in the core is local configuration, not a successful network test. */
export function connectionStateLabel(state: NativeConnectionState): string {
  const labels: Record<NativeConnectionState, string> = {
    notConfigured: 'Not configured', ready: 'Configured. Availability not checked', authorizationRequired: 'Authorization required',
    unavailable: 'Unavailable', vaultLocked: 'Credential store locked', unsupported: 'Not supported', revocationUnconfirmed: 'Revocation not confirmed',
  };
  return labels[state];
}
