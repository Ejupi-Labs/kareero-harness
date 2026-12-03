// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from 'vitest';
import { mountPortalCheckpoint } from './portal-checkpoint';

const selection = {
  attemptId: 'bc0d151c-8257-4609-ac0d-73db06118414',
  previewId: '9d42b544-9d36-4327-91a8-78168020b924',
};
let root: HTMLElement;
beforeEach(() => {
  root = document.createElement('section');
  document.body.replaceChildren(root);
});
const button = (label: string) => Array.from(root.querySelectorAll('button')).find(b => b.textContent === label);
async function settled() {
  await vi.waitFor(() => expect(root.querySelector('[aria-busy]')).toBeNull());
}

it('requires explicit setup and use and keeps the human check on the approved attempt', async () => {
  const states = ['unregistered', 'enrolled', 'humanStepRequired', 'ready'];
  const native = vi.fn(async () => ({ ...selection, state: states.shift() }));
  const close = mountPortalCheckpoint(root, selection, native);
  await settled();
  for (const label of ['Create the portal credential', 'Use the portal credential', 'Check this attempt']) {
    const control = button(label)!;
    control.focus();
    control.click();
    await settled();
  }
  expect(native.mock.calls).toEqual(['check','setUp','use','check'].map(action => [
    'review_portal_checkpoint', { input: { ...selection, action } },
  ]));
  expect(root.querySelector('[role=status]')?.textContent).toContain('checks are complete');
  expect(button('Check this attempt')).toBeUndefined();
  expect(document.activeElement).toBe(root.querySelector('[role=status]'));
  close();
});

it('recovers a locked attempt with a read before offering explicit use again', async () => {
  const native = vi.fn().mockResolvedValueOnce({ ...selection, state: 'enrolled' })
    .mockRejectedValueOnce('vaultUnavailable')
    .mockResolvedValueOnce({ ...selection, state: 'enrolled' })
    .mockResolvedValueOnce({ ...selection, state: 'humanStepRequired' });
  mountPortalCheckpoint(root, selection, native);
  await settled();
  button('Use the portal credential')!.click();
  await settled();
  expect(root.querySelector('[role=status]')?.textContent).toContain('Unlock');
  expect(button('Use the portal credential')).toBeUndefined();
  button('Check this attempt')!.click();
  await settled();
  button('Use the portal credential')!.click();
  await settled();
  expect(root.querySelector('[role=status]')?.textContent).toContain('human confirmation');
});

it('withholds actions for a receipt from another preview or a disposed panel', async () => {
  const native = vi.fn().mockResolvedValue({ ...selection, previewId: selection.attemptId, state: 'ready' });
  const close = mountPortalCheckpoint(root, selection, native);
  await settled();
  expect(root.querySelector('[role=status]')?.textContent).toContain('could not confirm');
  close();
  button('Check this attempt')!.click();
  expect(native).toHaveBeenCalledTimes(1);
});
