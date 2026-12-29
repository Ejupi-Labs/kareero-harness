// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { letterFilePanel } from './campaign-letter-file-panel';
import type { LetterFileService } from './campaign-letter-file';
import { personalLetterNotice } from './personal-letter-delivery';

it.each([true, false])('says before a letter file is saved that a personal letter cannot be sent (personal: %s)', hasLocalLetter => {
  const { panel } = letterFilePanel(document, { hasLocalLetter } as LetterFileService, () => '', () => {}, () => false);
  expect(panel.textContent?.includes(personalLetterNotice)).toBe(hasLocalLetter);
});
