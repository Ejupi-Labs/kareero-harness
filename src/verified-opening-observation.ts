import { isGoalId } from './local-goals';
import { samePublication, type PacketPublication } from './campaign-packet-row';

export type ObservationVersion = PacketPublication & { observedAt: number; sourceUrl: string; apiUrl: string };
export type VerifiedSource = ObservationVersion & { title: string; text: string };

export function matchesSelectedObservation(received: ObservationVersion, selected: ObservationVersion) {
  return isGoalId(selected.verificationId) && selected.identity?.authority === 'greenhouse'
    && !!selected.identity.tenant && !!selected.identity.postingId
    && [selected.responseSha256, selected.contentSha256, selected.textSha256].every(value => /^[0-9a-f]{64}$/.test(value))
    && Number.isSafeInteger(selected.observedAt) && selected.observedAt === received.observedAt
    && !!selected.sourceUrl && selected.sourceUrl === received.sourceUrl
    && !!selected.apiUrl && selected.apiUrl === received.apiUrl
    && samePublication(received, selected);
}

export function matchesSelectedSource(received: VerifiedSource, selected: VerifiedSource) {
  return matchesSelectedObservation(received, selected)
    && typeof selected.text === 'string' && selected.text.length > 0 && received.text === selected.text
    && typeof selected.title === 'string' && selected.title.length > 0 && received.title === selected.title;
}

export function copySelectedSource(source: VerifiedSource): VerifiedSource {
  const { identity, verificationId, sourceUrl, apiUrl, observedAt, responseSha256, contentSha256, textSha256, title, text } = source;
  return { identity: { ...identity }, verificationId, sourceUrl, apiUrl, observedAt, responseSha256, contentSha256, textSha256, title, text };
}
