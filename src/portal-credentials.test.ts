// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createPortalCredentialSettings } from './portal-credentials';
import { portalPolicy, type PortalCredential, type PortalCredentialService } from './portal-credentials-native';

const row: PortalCredential = {
  credentialRef: 'sample',
  credentialRevision: 1,
  identity: { origin: 'https://careers.example.test', realm: { kind: 'tenant', key: 'north' }, account: 'Candidate' },
  enabled: true,
  localStatus: 'present',
  registrationStatus: 'none',
  lastSignInStatus: 'unchecked',
  policy: portalPolicy('manual'),
  writePending: false,
};

const wait = async () => { await Promise.resolve(); await Promise.resolve(); };
const find = <T extends HTMLElement>(parent: ParentNode, selector: string) => {
  const match = parent.querySelector<T>(selector);
  if (!match) throw new Error('Expected portal control ' + selector);
  return match;
};

function screen(overrides: Partial<PortalCredentialService> = {}) {
  const host = document.createElement('main');
  document.body.append(host);
  const service: PortalCredentialService = {
    list: vi.fn(async () => ({ entries: [row], nativeEntry: true, localPreparation: true })),
    check: vi.fn(async () => row),
    add: vi.fn(async () => row),
    replace: vi.fn(async () => ({ ...row, credentialRevision: 2 })),
    enable: vi.fn(async input => ({ ...row, enabled: input.enabled, credentialRevision: 2 })),
    setPolicy: vi.fn(async input => ({ ...row, policy: input.policy, credentialRevision: 2 })),
    remove: vi.fn(async () => null),
    review: vi.fn(async ({ identity, policy }) => ({
      reviewId: 'native-review', identity: { ...identity, origin: 'https://careers.example.test' },
      policy, expiresInSeconds: 120,
    })),
    stage: vi.fn(async () => ({ ...row, registrationStatus: 'proposed' as const })),
    ...overrides,
  };
  const page = createPortalCredentialSettings({ service, onBack: vi.fn(), makeId: () => 'mutation' });
  page.mount(host);
  return { host, page, service };
}
const click = (host: HTMLElement, action: string) => find<HTMLButtonElement>(host, '[data-portal-action="' + action + '"]').click();
const fillIdentity = (host: HTMLElement) => {
  find<HTMLInputElement>(host, '[name="origin"]').value = 'HTTPS://CAREERS.EXAMPLE.TEST:443/';
  find<HTMLInputElement>(host, '[name="account"]').value = 'Candidate';
  find<HTMLInputElement>(host, '[name="tenantMode"]').click();
  find<HTMLInputElement>(host, '[name="tenant"]').value = 'north';
  find<HTMLFormElement>(host, '[data-portal-form]').requestSubmit();
};

afterEach(() => document.body.replaceChildren());

describe('portal password Settings', () => {
  it('passes account metadata only and confirms exact removal separately', async () => {
    const { host, service } = screen();
    await wait();
    click(host, 'add');
    expect(host.querySelector('input[type=password]')).toBeNull();
    fillIdentity(host);
    await wait();
    expect(service.add).toHaveBeenCalledWith({
      identity: { origin: 'HTTPS://CAREERS.EXAMPLE.TEST:443/', realm: { kind: 'tenant', key: 'north' }, account: 'Candidate' },
      mutationId: 'mutation',
    });
    click(host, 'remove');
    expect(host.textContent).toContain('Remove this sign-in?');
    expect(service.remove).not.toHaveBeenCalled();
    click(host, 'confirm-remove');
    await wait();
    expect(service.remove).toHaveBeenCalledExactlyOnceWith({ credentialRef: 'sample', expectedRevision: 1, mutationId: 'mutation' });
    expect(host.textContent).toContain('Local sign-in removed.');
  });

  it('uses one foreground review and stages exactly once', async () => {
    const { host, service } = screen();
    await wait();
    click(host, 'prepare');
    fillIdentity(host);
    await wait();
    expect(host.textContent).toContain('https://careers.example.test');
    expect(service.stage).not.toHaveBeenCalled();
    click(host, 'confirm-stage');
    await wait();
    expect(service.stage).toHaveBeenCalledExactlyOnceWith({ reviewId: 'native-review' });
    expect(host.textContent).toContain('Registration prepared');
  });

  it('applies a preset and preserves advanced exceptions', async () => {
    const { host, service } = screen();
    await wait();
    click(host, 'policy');
    const preset = find<HTMLSelectElement>(host, '[data-portal-policy=preset]');
    preset.value = 'delegable';
    preset.dispatchEvent(new Event('change', { bubbles: true }));
    const activation = find<HTMLSelectElement>(host, '[data-portal-policy=activate_registration]');
    activation.value = 'review';
    activation.dispatchEvent(new Event('change', { bubbles: true }));
    click(host, 'save-policy');
    await wait();
    expect(service.setPolicy).toHaveBeenCalledWith({
      credentialRef: 'sample', expectedRevision: 1, mutationId: 'mutation',
      policy: { ...portalPolicy('delegable'), activate_registration: 'review' },
    });
    expect(host.textContent).toContain('Custom choices');
  });

  it('ignores a stale native response after unmount', async () => {
    let settle!: (result: PortalCredential) => void;
    const { host, page } = screen({ replace: () => new Promise(resolve => { settle = resolve; }) });
    await wait();
    click(host, 'replace');
    page.unmount();
    host.replaceChildren();
    settle(row);
    await wait();
    expect(host.textContent).toBe('');
  });
});
