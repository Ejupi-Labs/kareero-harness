// The injected driver owns process, window and foreground measurements.
// Only fixed results leave this verifier. A result cannot attest its own inputs.
const identity = ['sessionId', 'targetId', 'profileId', 'origin', 'appPid', 'hwnd'];

function validBinding(sample, digest) {
  if (!sample || sample.foreground !== true || typeof sample.appSha256 !== 'string' || sample.appSha256.toLowerCase() !== digest ||
      !Number.isSafeInteger(sample.appPid) || sample.appPid <= 0 ||
      !Number.isFinite(sample.monotonicMs) || sample.monotonicMs < 0) return false;
  for (const field of ['sessionId', 'targetId', 'profileId', 'origin']) {
    if (typeof sample[field] !== 'string' || !sample[field].trim()) return false;
  }
  const handle = sample.hwnd;
  if (typeof handle === 'number') return Number.isSafeInteger(handle) && handle > 0;
  return typeof handle === 'string' && /^(?:[0-9]+|0x[0-9a-f]+)$/i.test(handle) && BigInt(handle) > 0n;
}

function failedStart(error) {
  try {
    const state = error?.ownedLaunchState;
    if (state === 'not-launched' || state === 'closed') return state;
  } catch {
    // An unreadable ownership report leaves the launch unresolved.
  }
  return 'unconfirmed';
}

export async function checkWindowSequence({appSha256, observations, startSession}) {
  if (typeof appSha256 !== 'string' || !/^[a-f0-9]{64}$/i.test(appSha256)) throw new TypeError('Expected executable digest');
  const digest = appSha256.toLowerCase();
  const sessions = new Set();
  const rows = [];
  let canStart = true;
  for (const observe of observations) {
    if (!canStart) {
      rows.push({observation: 'withheld', cleanup: 'withheld'});
      continue;
    }

    let session;
    try {
      session = await startSession();
    } catch (error) {
      const cleanup = failedStart(error);
      rows.push({observation: 'unavailable', cleanup});
      canStart = cleanup !== 'unconfirmed';
      continue;
    }

    let observation = 'unavailable';
    let cleanup = 'unconfirmed';
    try {
      const before = {...await session.bind()};
      if (validBinding(before, digest) && !sessions.has(before.sessionId)) {
        sessions.add(before.sessionId);
        const passed = await observe(session);
        if (passed === false) observation = 'failed';
        const after = await session.bind();
        const stable = validBinding(after, digest) && after.monotonicMs >= before.monotonicMs &&
          identity.every(field => before[field] === after[field]);
        observation = passed === true && stable ? 'passed' : 'failed';
      }
    } catch {
      // No complete observation was returned.
    } finally {
      try {
        const receipt = await session.close();
        if (receipt?.rootExited === true && receipt.ownedProcessesZero === true) cleanup = 'closed';
      } catch {
        // An empty session or an unsuccessful close cannot release the next start.
      }
    }
    if (observation === 'passed' && cleanup !== 'closed') observation = 'unavailable';
    rows.push({observation, cleanup});
    canStart = cleanup === 'closed';
  }
  return rows;
}
