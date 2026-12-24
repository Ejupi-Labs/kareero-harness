// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountSavedCvPassageReview } from './saved-cv-passage-review';
import type { TextComparison } from './saved-cv-receipt';

type Paragraphs = Extract<TextComparison, { state: 'matches' }>['paragraphs'];
const filename = 'Synthetic CV.docx';
const version = '12345678-1234-4234-8234-123456789abc';
const title = { style: 'title', text: 'Original CV title', source: { kind: 'opportunity' }, equivalent: false } as const;
const firstFact = { kind: 'fact', id: 'first-fact', revision: 'reviewed-revision' } as const;
const narrative = { kind: 'narrative', fileVersionId: 'earlier-narrative', contentDigest: 'a'.repeat(64) } as const;
const repeated = 'Profil synthétique · Contact privé';
const longer = ('أقرأ النص الذي حُفظ فعلاً. '.repeat(60) + '\nSecond line · résumé.').trim();
const body = (text: string, source: Paragraphs[number]['source'] = firstFact, equivalent = false): Paragraphs[number] =>
  ({ style: 'body', text, source, equivalent });

function mount(paragraphs: Paragraphs = [title, body(repeated), body(repeated), body(longer, narrative, true)]) {
  const opener = document.body.appendChild(document.createElement('button'));
  opener.textContent = 'Check name and contact details';
  opener.focus();
  let active = true;
  const onClose = vi.fn(() => opener.focus());
  const review = mountSavedCvPassageReview(document, { filename, version, language: 'fr-CH', paragraphs,
    current: () => active, onClose })!;
  document.body.append(review.panel);
  const panel = review.panel;
  const action = (name: string) => Array.from(panel.querySelectorAll('button')).find(node => node.textContent === name)!;
  const check = (name: string) => Array.from(panel.querySelectorAll('input[type="checkbox"]') as NodeListOf<HTMLInputElement>)
    .find(node => node.labels?.[0]?.textContent === name)!;
  const summary = panel.querySelector<HTMLElement>('[role="status"]')!;
  const jump = panel.querySelector('select')!;
  function go(number: number) {
    jump.focus();
    jump.value = String(number);
    jump.dispatchEvent(new Event('change', { bubbles: true }));
  }
  return { ...review, opener, onClose, action, check, summary, jump, go, retireOwner: () => { active = false; },
    words: () => panel.querySelector<HTMLElement>('[data-passage-text]')!,
    attribution: () => panel.querySelector<HTMLElement>('[data-passage-source]')! };
}

const name = 'Mark this passage as my name';
const contact = 'Mark this passage as contact details';
const essential = 'Mark this passage as essential text';

afterEach(() => document.body.replaceChildren());

describe('saved CV passage review', () => {
  it('starts on the first body occurrence with the complete original words, file and source', () => {
    const view = mount();
    expect(view.panel.hasAttribute('data-saved-cv-passage-review')).toBe(true);
    expect(view.heading.textContent).toBe('Check name and contact details');
    expect(document.activeElement).toBe(view.opener);
    expect(view.panel.textContent).toContain(filename);
    expect(view.panel.textContent).toContain(version);
    expect(view.panel.textContent).not.toContain(title.text);
    expect(view.summary.textContent).toContain('Paragraph 2 of 4');
    expect(view.summary.textContent).toContain('Name: Not selected');
    expect(view.summary.textContent).toContain('Contact details: Not selected');
    expect(view.summary.textContent).toContain('Essential text: Not selected');
    expect(view.panel.textContent).toContain('while this comparison is open');
    expect(view.words().textContent).toBe(repeated);
    expect(view.words().lang).toBe('fr-CH');
    expect(view.words().dir).toBe('auto');
    expect(view.attribution().textContent).toContain('Profile fact 1');
    expect(view.check(name).checked).toBe(false);
    expect(view.check(contact).checked).toBe(false);
    expect(view.check(essential).checked).toBe(false);
    expect(view.panel.querySelectorAll('[role="status"]')).toHaveLength(1);
  });

  it('distinguishes identical occurrences, reassigns the one name, and keeps or removes multiple marks', () => {
    const view = mount();
    view.check(name).focus();
    view.check(name).click();
    expect(document.activeElement).toBe(view.check(name));
    view.check(contact).click();
    view.check(essential).click();
    view.go(3);
    expect(view.words().textContent).toBe(repeated);
    expect(view.attribution().textContent).toContain('Profile fact 1');
    expect(view.check(name).checked).toBe(false);
    expect(view.check(contact).checked).toBe(false);
    view.check(name).click();
    view.check(contact).click();
    view.check(essential).click();
    expect(view.summary.textContent).toContain('Name: Paragraph 3');
    expect(view.summary.textContent).toContain('Contact details: Paragraphs 2, 3');
    expect(view.summary.textContent).toContain('Essential text: Paragraphs 2, 3');
    expect(view.jump.options[1].textContent).toContain('Contact details');
    view.go(2);
    expect(view.check(name).checked).toBe(false);
    expect(view.check(contact).checked).toBe(true);
    view.check(contact).click();
    expect(view.summary.textContent).toContain('Contact details: Paragraph 3');
    expect(view.summary.textContent).toContain('Essential text: Paragraphs 2, 3');
    view.go(3);
    view.check(name).click();
    expect(view.summary.textContent).toContain('Name: Not selected');
  });

  it('allows a reversible missing answer and describes how to correct the saved source', () => {
    const view = mount();
    view.panel.querySelector<HTMLDetailsElement>('details[data-passage-missing]')!.open = true;
    const missing = view.check('I can’t find my contact details');
    missing.focus();
    missing.click();
    expect(view.summary.textContent).toContain('Contact details: Could not find');
    expect(view.summary.textContent).toContain('Name: Not selected');
    expect(view.panel.textContent).toContain('save another version');
    expect(document.activeElement).toBe(missing);
    missing.click();
    expect(view.summary.textContent).toContain('Contact details: Not selected');
    missing.click();
    view.check(contact).click();
    expect(view.summary.textContent).toContain('Contact details: Paragraph 2');
    expect(missing.checked).toBe(false);
  });

  it('jumps to the last occurrence, preserves long right-to-left text and keeps predictable focus at both ends', () => {
    const paragraphs = [title, ...Array.from({ length: 62 }, (_, i) => body('Passage ' + (i + 2))), body(longer, narrative, true)];
    const view = mount(paragraphs);
    const previous = view.action('Previous paragraph');
    const next = view.action('Next paragraph');
    previous.focus(); previous.click();
    expect(document.activeElement).toBe(previous);
    expect(previous.getAttribute('aria-disabled')).toBe('true');
    expect(view.summary.textContent).toContain('Paragraph 2 of 64');
    view.go(63);
    expect(document.activeElement).toBe(view.jump);
    next.focus(); next.click();
    expect(next.getAttribute('aria-disabled')).toBe('true');
    expect(document.activeElement).toBe(next);
    next.click();
    expect(view.summary.textContent).toContain('Paragraph 64 of 64');
    expect(view.words().textContent).toBe(longer);
    expect(view.words().dir).toBe('auto');
    expect(view.attribution().textContent).toContain('Selected narrative');
    expect(view.attribution().textContent).toContain('Equivalent Unicode text');
    expect(view.jump.options).toHaveLength(63);
    expect(Array.from(view.jump.options).every(item => !item.textContent?.includes(longer))).toBe(true);
    expect(view.panel.querySelectorAll('button, input, select').length).toBeLessThan(12);
    expect(view.panel.querySelectorAll('[data-passage-text]')).toHaveLength(1);
  });

  it('closes explicitly and cannot carry old markings into a fresh or replaced comparison', () => {
    const view = mount();
    view.check(essential).click();
    const old = view.check(contact);
    const back = view.action('Return to saved text');
    back.focus(); back.click();
    expect(view.onClose).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe(view.opener);
    old.click(); back.click();
    expect(view.onClose).toHaveBeenCalledOnce();
    const fresh = mount();
    expect(fresh.check(essential).checked).toBe(false);
    fresh.retireOwner();
    fresh.check(name).click();
    expect(fresh.summary.textContent).toContain('Name: Not selected');
    fresh.dispose();
    fresh.action('Return to saved text').click();
    expect(fresh.onClose).not.toHaveBeenCalled();
  });

  it('offers no passage choices for an empty or title-only comparison', () => {
    for (const paragraphs of [[], [title]]) {
      expect(mountSavedCvPassageReview(document, { filename, version, language: 'fr-CH', paragraphs,
        current: () => true, onClose: vi.fn() })).toBeNull();
    }
  });
});
