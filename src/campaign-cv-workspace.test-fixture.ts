import { expect, vi } from 'vitest';
import { createProfileAdapter, type ConfirmationIntent, type Fact } from './local-profile-facts';

const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const proposal = 'Retained wording before leaving the workspace.';
const label = (root: HTMLElement, name: string) => {
  const element = Array.from(root.querySelectorAll<HTMLButtonElement>('button')).find(button => button.textContent === name && !button.hidden);
  if (!element) throw Error(`Missing ${name}`);
  return element;
};
const activate = (element: HTMLButtonElement) => { element.focus(); element.click(); };

export async function leaveDirtyWording(root: HTMLElement, destination: 'Today' | 'Settings' | 'Document review history') {
  const row = root.querySelector('.campaign-cv-sections li')!;
  const before = row.textContent;
  activate(row.querySelector<HTMLButtonElement>('[data-cv-focus^="down-"]')!);
  const movedFirst = root.querySelector('.campaign-cv-sections li')?.textContent;
  expect(movedFirst).not.toBe(before);
  activate(root.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')!);
  const field = root.querySelector<HTMLTextAreaElement>('#campaign-cv-wording-proposal')!;
  field.value = proposal; field.dispatchEvent(new Event('input', { bubbles: true }));
  field.setSelectionRange(3, 11);
  for (const name of new Set(['Today', 'Settings', destination])) {
    activate(label(root, name)); await tick();
    const keep = label(root, 'Keep editing');
    expect(document.activeElement).toBe(keep);
    activate(keep); await tick();
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe(proposal);
    expect([field.selectionStart, field.selectionEnd]).toEqual([3, 11]);
  }
  // Returning to the same spelling does not renew an earlier decision.
  activate(label(root, destination)); await tick();
  const previous = label(root, 'Discard unsaved wording');
  for (const value of [proposal + ' revised', proposal]) {
    field.value = value;
    field.dispatchEvent(new Event('input', { bubbles: true }));
  }
  activate(previous); await tick();
  expect(root.querySelector('#campaign-cv-wording-proposal')).toBe(field);
  expect(field.value).toBe(proposal);

  activate(label(root, destination)); await tick();
  expect(field.isConnected).toBe(true);
  const discard = label(root, 'Discard unsaved wording');
  expect(discard).not.toBe(previous);
  // A native selection notification can follow the move to the prompt.
  field.ownerDocument.dispatchEvent(new Event('selectionchange'));
  expect(document.activeElement).toBe(label(root, 'Keep editing'));
  activate(discard); await tick();
  expect(root.querySelector('#campaign-cv-wording-proposal')).toBeNull();
  if (destination === 'Document review history') expect(label(root, 'Back to goal')).toBeTruthy();
  else expect(root.querySelector(`[data-action="${destination.toLowerCase()}"]`)?.getAttribute('aria-current')).toBe('page');
  return movedFirst;
}

export function profileSourceFixture(original: Fact) {
  let fact = original;
  let barrier: Promise<void> | undefined;
  const invoke = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'list_profile_facts') return { facts: [fact] };
    if (command === 'get_profile_fact') {
      expect(args?.input).toEqual({ factId: original.id });
      await barrier;
      return { fact };
    }
    expect(command).toBe('confirm_profile_fact');
    const input = args?.input as ConfirmationIntent;
    expect(input.factId).toBe(original.id);
    expect(input.expectedRevision).toBe(original.revision);
    fact = { ...original, contribution: input.contribution, revision: input.requestId };
    return {
      outcome: 'committed', currentFact: fact, receipt: {
        requestId: input.requestId, factId: fact.id, baseRevision: original.revision,
        resultRevision: fact.revision, confirmedAt: fact.confirmedAt,
      },
    };
  });
  return { adapter: createProfileAdapter(invoke), invoke, original, pauseRead() {
    let finish!: () => void;
    barrier = new Promise(resolve => { finish = resolve; });
    return finish;
  } };
}

export async function verifyCareerProfileRoundTrip(root: HTMLElement, profile: ReturnType<typeof profileSourceFixture>) {
  activate(root.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')!);
  const field = root.querySelector<HTMLTextAreaElement>('#campaign-cv-wording-proposal')!;
  const selectedOccurrence = root.querySelector('#campaign-cv-wording-occurrence')?.textContent;
  field.value = proposal; field.dispatchEvent(new Event('input', { bubbles: true }));
  field.setSelectionRange(3, 11, 'backward');
  const verifyRestored = () => {
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe(proposal);
    expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([3, 11, 'backward']);
    expect(root.querySelector('#campaign-cv-wording-occurrence')?.textContent).toBe(selectedOccurrence);
  };

  activate(label(root, 'Correct source in Career profile')); await tick();
  expect(root.querySelector('[data-profile-action="back"]')?.textContent).toBe('Back to CV wording');
  const release = profile.pauseRead();
  activate(label(root, 'Back to CV wording'));
  verifyRestored();
  expect(label(root, 'Review wording').getAttribute('aria-disabled')).toBe('true');
  release(); await tick();
  expect(root.textContent).toContain('Returned to CV wording. The confirmed source is unchanged.');
  expect(label(root, 'Review wording').getAttribute('aria-disabled')).toBe('false');
  expect(profile.invoke.mock.calls.filter(([name]) => name === 'confirm_profile_fact')).toHaveLength(0);

  activate(label(root, 'Correct source in Career profile')); await tick();
  activate(root.querySelector<HTMLButtonElement>(`[data-profile-action="edit:${profile.original.id}"]`)!);
  await tick();
  const contribution = root.querySelector<HTMLTextAreaElement>('#profile-contribution')!;
  contribution.value = 'Corrected this confirmed contribution.';
  contribution.dispatchEvent(new Event('input', { bubbles: true }));
  activate(label(root, 'Review fact'));
  activate(label(root, 'Confirm and save')); await tick();
  expect(root.textContent).toContain('Corrected this confirmed contribution.');
  activate(label(root, 'Back to CV wording')); await tick();
  verifyRestored();
  expect(root.textContent).toContain('The confirmed source changed. Your wording is retained.');
  expect(label(root, 'Review wording').getAttribute('aria-disabled')).toBe('true');
  expect(profile.invoke.mock.calls.filter(([name]) => name === 'confirm_profile_fact')).toHaveLength(1);
  expect(profile.invoke.mock.calls.filter(([name]) => name === 'get_profile_fact')).toHaveLength(3);
}
