import { expect } from 'vitest';
import type { DraftView } from './campaign-cv-draft';

export function verifyUnsavedOmissionAndPlacement(root: HTMLElement, draft: DraftView) {
  const [a, b, c] = draft.head.order;
  const control = (key: string) => root.querySelector<HTMLButtonElement>(`[data-cv-focus="${key}"]`)!;
  const activate = (key: string) => { const button = control(key); expect(button).toBeTruthy(); button.focus(); button.click(); };
  const visibleOrder = () => [...root.querySelectorAll<HTMLElement>('.campaign-cv-sections h3')]
    .map(heading => heading.dataset.cvFocus?.slice('section-'.length));
  activate(`up-${c.id}`);
  expect(visibleOrder()).toEqual([a.id, c.id, b.id]);
  const name = control(`omit-${b.id}`).getAttribute('aria-label');
  const fact = draft.review.draft.facts.find(ref => ref.id === b.id)!;
  expect(name).toContain(fact.source);
  expect(name).toContain(control(`section-${b.id}`).textContent);
  expect(name).not.toContain(b.revision);
  const evidence = control(`omit-${b.id}`).closest('.profile-fact')?.querySelector('small');
  expect(evidence?.textContent).toContain(`${fact.source} · Revision ${b.revision}`);
  expect(name).toContain('Position 3 of 3');
  activate(`omit-${b.id}`);
  expect(visibleOrder()).toEqual([a.id, c.id]);
  expect(document.activeElement).toBe(control(`section-${c.id}`));
  expect(root.textContent).toContain('Unsaved omission');
  expect(control('omitted-sections').parentElement?.textContent).toContain(fact.contribution.split('\n')[0]);
  activate(`up-${c.id}`);
  expect(visibleOrder()).toEqual([c.id, a.id]);
  expect(control('save-omission').getAttribute('aria-disabled')).toBe('true');
  control('save-omission').click();
  activate('undo-omission');
  expect(visibleOrder()).toEqual([c.id, a.id]);
  expect(root.textContent).toContain('at position 2 of 3');
  activate('confirm-undo-omission');
  expect(visibleOrder()).toEqual([c.id, b.id, a.id]);
  expect(document.activeElement).toBe(control(`section-${b.id}`));
  activate('undo');
  expect(visibleOrder()).toEqual([a.id, c.id, b.id]);
  activate('undo');
  expect(visibleOrder()).toEqual([a.id, b.id, c.id]);
  expect(control('order-save').getAttribute('aria-disabled')).toBe('true');
}
