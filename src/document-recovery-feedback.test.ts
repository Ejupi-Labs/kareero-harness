// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { documentRecoveryFeedback, focusDocumentRecovery, watchDocumentRecoveryFocus } from './document-recovery-feedback';

afterEach(() => {
  document.body.replaceChildren();
  document.documentElement.scrollTop = 0;
});

it('reveals the entire recovery group only while the original action owns focus and scrolling', () => {
  const host = document.body.appendChild(document.createElement('main'));
  const status = document.createElement('p');
  status.textContent = 'This file save is unconfirmed.';
  const check = document.createElement('button');
  check.dataset.cvFocus = 'file-check';
  check.textContent = 'Check this file save';
  const group = host.appendChild(documentRecoveryFeedback(status, check, 'file-save-status'));
  const scrollIntoView = vi.fn();
  group.scrollIntoView = scrollIntoView;
  const back = host.appendChild(document.createElement('button'));
  check.focus();
  const ownsRecoveryFocus = watchDocumentRecoveryFocus(host, '[data-cv-focus="file-check"]');

  expect(ownsRecoveryFocus.unchanged()).toBe(true);
  focusDocumentRecovery(check, ownsRecoveryFocus.unchanged());
  expect(scrollIntoView).toHaveBeenCalledOnce();
  expect(scrollIntoView).toHaveBeenCalledWith({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
  expect(group.querySelector(`#${check.getAttribute('aria-describedby')}`)).toBe(status);

  const scroll = document.scrollingElement ?? document.documentElement;
  scroll.scrollTop = 80;
  expect(ownsRecoveryFocus.stillFocused()).toBe(true);
  expect(ownsRecoveryFocus.unchanged()).toBe(false);
  focusDocumentRecovery(check, ownsRecoveryFocus.unchanged());
  expect(scrollIntoView).toHaveBeenCalledOnce();
  expect(scroll.scrollTop).toBe(80);

  scroll.scrollTop = 0;
  back.focus();
  expect(ownsRecoveryFocus.stillFocused()).toBe(false);
  expect(document.activeElement).toBe(back);
});
