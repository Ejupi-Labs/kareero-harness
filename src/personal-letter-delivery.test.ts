// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { letterFilePanel } from './campaign-letter-file-panel';
import type { LetterFileService } from './campaign-letter-file';
import { personalLetterNotice } from './personal-letter-delivery';

it.each([true, false])('says before a letter file is saved that a personal letter cannot be sent (personal: %s)', hasLocalLetter => {
  const { panel } = letterFilePanel(document, { hasLocalLetter } as LetterFileService, () => '', () => {}, () => false);
  expect(panel.textContent?.includes(personalLetterNotice)).toBe(hasLocalLetter);
});

it('suggests another way to send a personal letter only to someone who has not applied', () => {
  expect(personalLetterNotice).toContain('If you have not applied for the job yet, you can copy its wording');
});
