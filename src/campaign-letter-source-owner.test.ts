// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import type { Invoke } from './local-goals';

const factory = vi.hoisted(() => vi.fn((_options: unknown) => ({ mount: vi.fn(), unmount: vi.fn(), dispose: vi.fn() })));
vi.mock('./native-campaign-document-packet', () => ({ createNativeCampaignPacket: factory }));
import { mountCampaignPacketPicker } from './campaign-packet-picker';

const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const goalId = id(1), assessmentId = id(3), campaignId = id(2), contextId = id(4);
const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
const observation = { identity, verificationId: id(5), responseSha256: 'a'.repeat(64),
  contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64) };
const selection = { goalId, vacancyId: 'd'.repeat(64), postingIndex: 0, revision: 'e'.repeat(64) };
const flush = async () => { for (let n = 0; n < 32; n++) await Promise.resolve(); };
afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); factory.mockClear(); });

it.each(['Campaign', 'Panta'] as const)('binds the adopted %s publication without borrowing later evidence', async scope => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const panta = scope === 'Panta';
  const target = panta ? { sourceKind: 'panta_local' as const, goalId, contextId, assessmentId, selection, observation }
    : { goalId, campaignId, assessmentId };
  const candidate = { version: 1, status: 'candidate', ...target, vacancyId: selection.vacancyId, title: 'Paper operator', organization: 'Synthetic Mill',
    officialIdentity: identity, candidateDigest: 'f'.repeat(64),
    eligibility: { goalId, assessmentId, vacancySourceIdentity: identity, observationRevision: structuredClone(observation) } };
  const adopted = { ...candidate, status: 'adopted', vacancyId: selection.vacancyId, selection };
  const call = vi.fn<Invoke>(async (_name, args) => {
    const action = (args?.input as { action: string }).action;
    if (action === (panta ? 'get_panta' : 'get')) return candidate;
    if (action === (panta ? 'adopt_panta' : 'adopt')) return adopted;
    throw Error('Unexpected request');
  });
  const host = document.body.appendChild(document.createElement('main'));
  const picker = mountCampaignPacketPicker(host, { goalId, target, onBack: vi.fn(), announce: vi.fn(), call });
  await flush();
  const control = [...host.querySelectorAll('button')].find(node => node.textContent === 'Review documents for this vacancy')!;
  control.focus(); control.click(); await flush();
  expect(factory).toHaveBeenCalledTimes(1);
  const options = factory.mock.calls[0][0] as unknown as { publication?: unknown; letterPublication?: unknown };
  expect(options.letterPublication).toEqual(observation);
  expect(options.publication).toEqual(panta ? observation : undefined);
  adopted.eligibility.observationRevision.responseSha256 = '9'.repeat(64);
  expect(options.letterPublication).toEqual(observation);
  expect(call.mock.calls.map(([, args]) => (args?.input as { action: string }).action)).toEqual([
    panta ? 'get_panta' : 'get', panta ? 'adopt_panta' : 'adopt',
  ]);
  picker.dispose();
});

it('rejects a changed retained Panta publication before entering Materials', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const target = { sourceKind: 'panta_local' as const, goalId, contextId, assessmentId, selection, observation };
  const candidate = { version: 1, status: 'candidate', ...target, vacancyId: selection.vacancyId, title: 'Paper operator', organization: null,
    officialIdentity: identity, candidateDigest: 'f'.repeat(64),
    eligibility: { goalId, assessmentId, vacancySourceIdentity: identity, observationRevision: observation } };
  const call = vi.fn<Invoke>(async (_name, args) => (args?.input as { action: string }).action === 'get_panta' ? candidate :
    { ...candidate, status: 'adopted', vacancyId: selection.vacancyId, selection,
      eligibility: { ...candidate.eligibility, observationRevision: { ...observation, verificationId: id(6) } } });
  const host = document.body.appendChild(document.createElement('main'));
  const picker = mountCampaignPacketPicker(host, { goalId, target, onBack: vi.fn(), announce: vi.fn(), call });
  await flush();
  const control = [...host.querySelectorAll('button')].find(node => node.textContent === 'Review documents for this vacancy')!;
  control.focus(); control.click(); await flush();
  expect(factory).not.toHaveBeenCalled();
  expect(host.textContent).toContain('Could not confirm this assessment');
  picker.dispose();
});

it('keeps Campaign documents available while withholding an invalid letter source', async () => {
  const target = { goalId, campaignId, assessmentId };
  const candidate = { version: 1, status: 'candidate', ...target, vacancyId: selection.vacancyId, title: 'Paper operator', organization: null,
    officialIdentity: identity, candidateDigest: 'f'.repeat(64) };
  const call = vi.fn<Invoke>(async (_name, args) => (args?.input as { action: string }).action === 'get' ? candidate :
    { ...candidate, status: 'adopted', vacancyId: selection.vacancyId, selection,
      eligibility: { goalId, assessmentId, vacancySourceIdentity: identity,
        observationRevision: { ...observation, responseSha256: 'invalid' } } });
  const host = document.body.appendChild(document.createElement('main'));
  const picker = mountCampaignPacketPicker(host, { goalId, target, onBack: vi.fn(), announce: vi.fn(), call });
  await flush();
  const control = [...host.querySelectorAll('button')].find(node => node.textContent === 'Review documents for this vacancy')!;
  control.click(); await flush();
  expect(factory).toHaveBeenCalledTimes(1);
  const options = factory.mock.calls[0][0] as unknown as { letterPublication?: unknown; publication?: unknown };
  expect(options.letterPublication).toBeUndefined();
  expect(options.publication).toBeUndefined();
  picker.dispose();
});
