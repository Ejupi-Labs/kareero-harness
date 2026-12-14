const countersByObserver = {
  nativeAdmission: ['sourceRequestsDispatched'],
  sourceReceiver: [
    'allowedSourceRequests',
    'blockedConnections',
    'blockedRequests',
    'blockedDeliveries',
  ],
  desktopBrowser: ['browserNavigations'],
  durableReadback: [
    'companyIdentityChanges',
    'associationChanges',
    'observationChanges',
    'followOutcomeChanges',
    'sourceStateChanges',
  ],
  applicationLedger: [
    'applicationChanges',
    'deliveryAttemptChanges',
    'packetChanges',
    'approvalChanges',
    'messageChanges',
    'submissionChanges',
    'modelRequests',
    'mandateChanges',
  ],
  presentation: ['staleDisclosures'],
} as const;

export type EffectObserver = keyof typeof countersByObserver;

export type EffectCounter = (typeof countersByObserver)[EffectObserver][number];

export type EffectExpectation = Readonly<Partial<Record<EffectCounter, number>>>;

export interface ObservedEffects {
  actionId: string;
  observer: EffectObserver;
  counts: Readonly<Record<string, number>>;
}

const observers = Object.keys(countersByObserver) as EffectObserver[];
const knownCounters = new Set<string>(observers.flatMap(observer => countersByObserver[observer]));

function isCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

// Feed native dispatch and independent receiver deltas, changed records from
// authoritative readback (including in-place changes), and presentation counts.
// Every observer reports its own counters, including explicit zeros.
export function compareActionEffects(
  actionId: string,
  expected: EffectExpectation,
  measured: readonly ObservedEffects[],
): string[] {
  const differences: string[] = [];
  for (const [counter, value] of Object.entries(expected)) {
    if (!knownCounters.has(counter) || !isCount(value)) {
      differences.push(`invalid expected counter ${counter}`);
    }
  }

  for (const row of measured) {
    if (row.actionId !== actionId) differences.push(`unexpected action ${row.actionId}`);
    if (!Object.hasOwn(countersByObserver, row.observer)) differences.push(`unexpected observer ${row.observer}`);
  }
  for (const observer of observers) {
    const records = measured.filter(row => row.actionId === actionId && row.observer === observer);
    if (records.length !== 1) {
      differences.push(`expected one ${observer} observation, received ${records.length}`);
      continue;
    }

    const { counts } = records[0];
    const allowedCounters: readonly EffectCounter[] = countersByObserver[observer];
    for (const counter of Object.keys(counts)) {
      if (!allowedCounters.some(allowed => allowed === counter)) {
        differences.push(`unexpected ${observer} counter ${counter}`);
      }
    }
    for (const counter of allowedCounters) {
      const observed = counts[counter];
      if (!Object.hasOwn(counts, counter) || !isCount(observed)) {
        differences.push(`missing or invalid ${observer} counter ${counter}`);
        continue;
      }
      const anticipated = expected[counter] ?? 0;
      if (observed !== anticipated) {
        differences.push(`${observer}.${counter}: expected ${anticipated}, observed ${observed}`);
      }
    }
  }

  return differences;
}
