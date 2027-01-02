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

const wait = () => new Promise(resolve => setTimeout(resolve, 0));
const find = <T extends HTMLElement>(parent: ParentNode, selector: string) => {
  const match = parent.querySelector<T>(selector);
  if (!match) throw new Error('Expected portal control ' + selector);
  return match;
};

function screen(overrides: Partial<PortalCredentialService> = {}) {
  const host = document.createElement('main');
  document.body.append(host);
  const service: PortalCredentialService = {
    list: vi.fn(async () => ({
      entries: [row], nativeEntry: true, localPreparation: true, terminalEntry: false, nextCursor: null,
    })),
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
  const announce = vi.fn();
  const page = createPortalCredentialSettings({ service, announce, onBack: vi.fn(), makeId: () => 'mutation' });
  page.mount(host);
  return { host, page, service, announce };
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

  it('says to open Kareero again only when the list cannot be read twice in a row', async () => {
    const restart = 'If it still cannot be read, close Kareero and open it again.';
    let readable = false;
    const { host } = screen({ list: vi.fn(async () => {
      if (!readable) throw 'unavailable';
      return { entries: [], nativeEntry: true, localPreparation: true, terminalEntry: false, nextCursor: null };
    }) });
    await wait();
    expect(host.textContent).toContain('The local portal password manager is unavailable.');
    expect(host.textContent).not.toContain(restart);
    click(host, 'refresh');
    await wait();
    expect(host.textContent).toContain(restart);
    readable = true;
    click(host, 'refresh');
    await wait();
    expect(host.textContent).not.toContain(restart);
    readable = false;
    click(host, 'refresh');
    await wait();
    expect(host.textContent).not.toContain(restart);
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

  it('navigates bounded pages and resets the cursor on search', async () => {
    const second = { ...row, credentialRef: 'next', identity: { ...row.identity, account: 'Second page account' } };
    const { host, service } = screen({
      list: vi.fn(async input => ({
        entries: input?.search ? [] : input?.cursor ? [second] : [row],
        nativeEntry: true, localPreparation: true, terminalEntry: false,
        nextCursor: input?.search || input?.cursor ? null : 'cursor-two',
      })),
    });
    await wait();
    click(host, 'next');
    await wait();
    expect(service.list).toHaveBeenLastCalledWith({ search: '', cursor: 'cursor-two' });
    expect(host.textContent).toContain('Second page account');
    click(host, 'previous');
    await wait();
    expect(service.list).toHaveBeenLastCalledWith({ search: '', cursor: null });
    click(host, 'next');
    await wait();
    find<HTMLInputElement>(host, '[name=portalSearch]').value = 'No match';
    find<HTMLFormElement>(host, '[data-portal-search]').requestSubmit();
    await wait();
    expect(service.list).toHaveBeenLastCalledWith({ search: 'No match', cursor: null });
    expect(find(host, '[role=status]').textContent).toBe('No accounts match your search.');
    expect(host.querySelector('[data-portal-action=previous]')).toBeNull();
    expect(host.querySelector('[data-portal-action=next]')).toBeNull();
  });

  it('announces an empty later search page when its last match was removed before Next', async () => {
    const accounts = ['Alpine A', 'Alpine B', 'Alpine C'].map(account => ({
      ...row, credentialRef: account, identity: { ...row.identity, account },
    }));
    const { host, service, announce } = screen({
      list: vi.fn(async ({ search = '', cursor = null } = {}) => {
        const matches = accounts.filter(entry => entry.identity.account.includes(search));
        return {
          entries: cursor ? matches.slice(2) : matches.slice(0, 2),
          nextCursor: !cursor && matches.length > 2 ? 'after-second-account' : null,
          nativeEntry: true, localPreparation: true, terminalEntry: false,
        };
      }),
    });
    await wait();
    find<HTMLInputElement>(host, '[name=portalSearch]').value = 'Alpine';
    find<HTMLFormElement>(host, '[data-portal-search]').requestSubmit();
    await wait();
    expect(host.querySelectorAll('.portal-row')).toHaveLength(2);
    accounts.pop();

    click(host, 'next');
    await wait();
    const request = { search: 'Alpine', cursor: 'after-second-account' };
    const emptyPage = 'No accounts remain on this page. Go to the previous page or refresh.';
    const status = find(host, '[role=status]');
    expect(service.list).toHaveBeenLastCalledWith(request);
    expect(status.textContent).toBe(emptyPage);
    expect(announce).toHaveBeenLastCalledWith(emptyPage);
    expect(document.activeElement).toBe(status);
    expect(host.textContent).not.toContain('No accounts match your search.');
    expect(host.querySelectorAll('.portal-row')).toHaveLength(0);
    expect(find<HTMLButtonElement>(host, '[data-portal-action=previous]').disabled).toBe(false);
    expect(find<HTMLButtonElement>(host, '[data-portal-action=next]').disabled).toBe(true);

    click(host, 'refresh');
    await wait();
    expect(service.list).toHaveBeenLastCalledWith(request);
    expect(find(host, '[role=status]').textContent).toBe(emptyPage);
    click(host, 'previous');
    await wait();
    expect(service.list).toHaveBeenLastCalledWith({ search: 'Alpine', cursor: null });
    expect(find<HTMLInputElement>(host, '[name=portalSearch]').value).toBe('Alpine');
    expect(host.querySelectorAll('.portal-row')).toHaveLength(2);
    expect(host.textContent).toContain('Alpine A');
    expect(host.textContent).toContain('Alpine B');
    expect(host.textContent).not.toContain('Alpine C');
  });

  it('refreshes the bounded current page after add without inserting into filtered results', async () => {
    const { host, service } = screen({
      list: vi.fn(async input => ({
        entries: input?.search ? [] : [row],
        nativeEntry: true, localPreparation: true, terminalEntry: false, nextCursor: null,
      })),
    });
    await wait();
    find<HTMLInputElement>(host, '[name=portalSearch]').value = 'not this account';
    find<HTMLFormElement>(host, '[data-portal-search]').requestSubmit();
    await wait();
    click(host, 'add');
    fillIdentity(host);
    await wait();
    expect(service.list).toHaveBeenLastCalledWith({ search: 'not this account', cursor: null });
    expect(host.querySelector('.portal-row')).toBeNull();
    expect(host.textContent).toContain('Portal sign-in saved on this device.');
  });
});
