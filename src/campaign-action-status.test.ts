// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { mountCampaignActionStatus } from './campaign-action-status';

describe('discovery-only campaign actions', () => {
  it('states that each external action is unavailable without presenting saved choices', () => {
    const host = document.createElement('div'); const open = vi.fn(); mountCampaignActionStatus(host, 'not_reported', open);
    expect(host.querySelectorAll('li')).toHaveLength(4);
    expect(host.textContent).toContain('Share documents — not yet available');
    expect(host.querySelectorAll('button')).toHaveLength(0); expect(open).not.toHaveBeenCalled();
  });
  it('offers the separately owned settings route only for the reported checkpoint', () => {
    const host = document.createElement('div'); const open = vi.fn(); const unmount = mountCampaignActionStatus(host, 'portal_access_required', open);
    expect(host.textContent).toContain('needs access to the portal'); host.querySelector('button')!.click(); expect(open).toHaveBeenCalledTimes(1);
    expect(host.textContent).not.toContain('Resume'); const old = host.querySelector('button')!; unmount(); old.click(); expect(open).toHaveBeenCalledTimes(1); expect(host.childElementCount).toBe(0);
  });
});
