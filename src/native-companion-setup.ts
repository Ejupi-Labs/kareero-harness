import { invoke } from '@tauri-apps/api/core';
import type { CompanionSetup } from './companion-setup';
import type { Invoke } from './local-goals';

const companionId = 'ecmebohahpppjkdmbelpjhgjajogncjk';

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? value as Record<string, unknown> : null;
}

export function createNativeCompanionSetup(call: Invoke = invoke): CompanionSetup {
  return async action => {
    try {
      const input = action === 'status' ? { action } : { action, extensionId: companionId };
      const result = record(await call('manage_companion_connection', { input }));
      if (result?.status === 'paired' && typeof result.extensionId === 'string') {
        return { status: result.extensionId === companionId ? 'paired' : 'conflict', extensionId: companionId };
      }
      if (result?.status === 'unpaired') return { status: 'unpaired', extensionId: companionId };
    } catch (error) {
      const code = record(error)?.code;
      if (code === 'unsupported_platform') return { status: 'unsupported', extensionId: companionId };
      if (code === 'pairing_conflict') return { status: 'conflict', extensionId: companionId };
    }
    return { status: 'unavailable', extensionId: companionId };
  };
}
