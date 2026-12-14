import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  compareActionEffects,
  type EffectExpectation,
  type ObservedEffects,
} from '../tests/followed-companies/effect-ledger';

interface CompanyFixture {
  workspaces: Record<'primary' | 'foreign', {
    identity: string;
    goals: Record<string, { id: string; title: string }>;
  }>;
  companies: Record<'rail' | 'hospitality', {
    organizationId: string;
    displayName: string;
    qualifier: string;
    sourceUrl: string;
    sharedDomainUrl: string;
  }>;
  observations: Record<string, {
    company: 'rail' | 'hospitality';
    observedAt: string;
    publisherDate: string | null;
    excerpt: string;
    vacancyOnlyExcerpt?: string;
    body: string;
    channel: { destination: string; scope: string } | null;
  }>;
  follows: Record<string, {
    goal: string;
    observation: string;
    reason: string;
    association: string;
    request: string;
  }>;
  actionEffects: Record<string, EffectExpectation>;
}

const fixtureUrl = new URL('../tests/followed-companies/followed-company-fixture.json', import.meta.url);
const fixture: CompanyFixture = JSON.parse(readFileSync(fixtureUrl, 'utf8'));

// Synthetic measurements exercise the verifier without observing product effects.
function zeroEffectMeasurements(actionId: string): ObservedEffects[] {
  return [
    { actionId, observer: 'nativeAdmission', counts: { sourceRequestsDispatched: 0 } },
    { actionId, observer: 'sourceReceiver', counts: {
      allowedSourceRequests: 0, blockedConnections: 0, blockedRequests: 0, blockedDeliveries: 0,
    } },
    { actionId, observer: 'desktopBrowser', counts: { browserNavigations: 0 } },
    { actionId, observer: 'durableReadback', counts: {
      companyIdentityChanges: 0, associationChanges: 0, observationChanges: 0,
      followOutcomeChanges: 0, sourceStateChanges: 0,
    } },
    { actionId, observer: 'applicationLedger', counts: {
      applicationChanges: 0, deliveryAttemptChanges: 0, packetChanges: 0, approvalChanges: 0,
      messageChanges: 0, submissionChanges: 0, modelRequests: 0, mandateChanges: 0,
    } },
    { actionId, observer: 'presentation', counts: { staleDisclosures: 0 } },
  ];
}

describe('followed company fixture', () => {
  it('keeps namesake companies distinguishable even when they share an official domain', () => {
    const { rail, hospitality } = fixture.companies;
    expect(rail.displayName).toBe(hospitality.displayName);
    expect(rail.organizationId).not.toBe(hospitality.organizationId);
    expect(rail.qualifier).not.toBe(hospitality.qualifier);
    expect(new URL(rail.sourceUrl).hostname).not.toBe(new URL(hospitality.sourceUrl).hostname);
    expect(new URL(rail.sharedDomainUrl).origin).toBe(new URL(hospitality.sharedDomainUrl).origin);
    expect(new URL(rail.sharedDomainUrl).pathname).not.toBe(new URL(hospitality.sharedDomainUrl).pathname);
    for (const url of [rail.sourceUrl, hospitality.sourceUrl, rail.sharedDomainUrl, hospitality.sharedDomainUrl]) {
      expect(new URL(url).hostname).toMatch(/\.example$/);
    }
  });

  it('ties separate reasons, observations and original requests to two goals following the same company', () => {
    const { railForRailGoal, railForOperationsGoal } = fixture.follows;
    const first = fixture.observations[railForRailGoal.observation];
    const second = fixture.observations[railForOperationsGoal.observation];
    expect(first.company).toBe(second.company);
    expect(first.observedAt).not.toBe(second.observedAt);
    expect(first.excerpt).not.toBe(second.excerpt);
    expect(railForRailGoal.goal).not.toBe(railForOperationsGoal.goal);
    expect(railForRailGoal.reason).not.toBe(railForOperationsGoal.reason);
    expect(railForRailGoal.association).not.toBe(railForOperationsGoal.association);
    expect(railForRailGoal.request).not.toBe(railForOperationsGoal.request);

    const { primary, foreign } = fixture.workspaces;
    expect(primary.identity).not.toBe(foreign.identity);
    expect(primary.goals.rail).toEqual(foreign.goals.rail);
    expect(primary.goals.operations.title).toBe(foreign.goals.operations.title);
    expect(primary.goals.operations.id).not.toBe(foreign.goals.operations.id);
  });

  it('retains the invitation, generic contact and vacancy-only controls as distinct dated evidence', () => {
    const { railForRailGoal, hospitalityForRailGoal, railWithoutChannel, hospitalityWithChannel } = fixture.observations;
    expect(railForRailGoal.channel?.destination).toBe('https://alder-rail.example/unsolicited-applications');
    expect(railForRailGoal.excerpt).toContain('welcome unsolicited rail applications');
    expect(hospitalityForRailGoal.excerpt).toContain('general enquiries');
    expect(hospitalityForRailGoal.vacancyOnlyExcerpt).toContain('vacancy only');
    expect(hospitalityForRailGoal.publisherDate).toBeNull();
    expect(hospitalityForRailGoal.channel).toBeNull();
    expect(railWithoutChannel.channel).toBeNull();
    expect(hospitalityWithChannel.channel?.scope).toBe('Hospitality operations');
    expect(railWithoutChannel.observedAt > railForRailGoal.observedAt).toBe(true);
    expect(hospitalityWithChannel.observedAt > hospitalityForRailGoal.observedAt).toBe(true);

    for (const observation of Object.values(fixture.observations)) {
      expect(observation.body).toContain(observation.excerpt);
      expect(observation.body).toContain(fixture.companies[observation.company].organizationId);
      if (observation.channel) expect(observation.body).toContain(observation.channel.destination);
    }
  });
});

describe('followed company effect ledger', () => {
  it('requires all independent observations and explicit zero counters for a passive cold reopen', () => {
    const actionId = 'cold-read';
    const observations = zeroEffectMeasurements(actionId);
    expect(compareActionEffects(actionId, fixture.actionEffects.reopenCold, observations)).toEqual([]);

    const incomplete = observations.filter(row => row.observer !== 'desktopBrowser');
    expect(compareActionEffects(actionId, fixture.actionEffects.reopenCold, incomplete)).toContain(
      'expected one desktopBrowser observation, received 0',
    );

    const uncounted = observations.map(row => row.observer === 'presentation' ? { ...row, counts: {} } : row);
    expect(compareActionEffects(actionId, fixture.actionEffects.reopenCold, uncounted)).toContain(
      'missing or invalid presentation counter staleDisclosures',
    );
  });

  it('keeps allowed receiver arrivals separate from blocked-recipient connections', () => {
    const actionId = 'controlled-source';
    const observations = zeroEffectMeasurements(actionId);
    const withConnections = observations.map(row => {
      if (row.observer === 'nativeAdmission') return { ...row, counts: { sourceRequestsDispatched: 1 } };
      if (row.observer === 'sourceReceiver') {
        return { ...row, counts: { ...row.counts, allowedSourceRequests: 1, blockedConnections: 1 } };
      }
      return row;
    });
    expect(compareActionEffects(actionId, fixture.actionEffects.lookupDeniedRedirect, withConnections)).toEqual([
      'sourceReceiver.blockedConnections: expected 0, observed 1',
    ]);
  });

  it('detects an in-place source state change on a losing Check despite matching request counts', () => {
    const actionId = 'losing-source-check';
    const withStateChange = zeroEffectMeasurements(actionId).map(row => {
      if (row.observer === 'nativeAdmission') return { ...row, counts: { sourceRequestsDispatched: 1 } };
      if (row.observer === 'sourceReceiver') return { ...row, counts: { ...row.counts, allowedSourceRequests: 1 } };
      if (row.observer === 'durableReadback') return { ...row, counts: { ...row.counts, sourceStateChanges: 1 } };
      return row;
    });
    expect(compareActionEffects(actionId, fixture.actionEffects.checkSourceLoses, withStateChange)).toEqual([
      'durableReadback.sourceStateChanges: expected 0, observed 1',
    ]);
  });

  it('rejects duplicate observers, crossed action measurements and unregistered counters', () => {
    const actionId = 'held-read';
    const observations = zeroEffectMeasurements(actionId);
    const duplicate = [...observations, observations[0]];
    expect(compareActionEffects(actionId, fixture.actionEffects.refuseForeignRequest, duplicate)).toContain(
      'expected one nativeAdmission observation, received 2',
    );
    const crossed = [...observations, { ...observations[0], actionId: 'earlier-lookup' }];
    expect(compareActionEffects(actionId, fixture.actionEffects.refuseForeignRequest, crossed)).toContain(
      'unexpected action earlier-lookup',
    );
    const unregistered = observations.map(row => row.observer === 'presentation'
      ? { ...row, counts: { ...row.counts, allowedSourceRequests: 0 } }
      : row);
    expect(compareActionEffects(actionId, fixture.actionEffects.refuseForeignRequest, unregistered)).toContain(
      'unexpected presentation counter allowedSourceRequests',
    );
  });
});
