// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountGoalMaterialHistory } from './goal-material-history';
import { draftContext, draftFixture } from './campaign-cv-draft.test-fixture';

afterEach(() => document.body.replaceChildren());

const goalId = draftContext.selection.goalId;
const settle = async () => { for (let turn = 0; turn < 24; turn++) await Promise.resolve(); };
const find = (label: string) => {
  const button = Array.from(document.querySelectorAll('button')).find(node => node.textContent === label);
  if (!button) throw Error('Missing button ' + label);
  return button;
};

it.each(['empty', 'unavailable', 'earlier review'])('keeps the original %s history mounted during a saved packet visit', async state => {
  const host = document.body.appendChild(document.createElement('main')), back = vi.fn();
  const call = vi.fn(async (command: string, _args?: Record<string, unknown>) => {
    if (command === 'list_campaign_materials') {
      if (state === 'unavailable') throw Error('review unavailable');
      return { reviews: state === 'empty' ? [] : [draftFixture(draftContext).review], nextBefore: null };
    }
    if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
    throw Error('unexpected command ' + command);
  });
  const history = mountGoalMaterialHistory(host, goalId, back, call);
  await settle();
  const section = host.querySelector<HTMLElement>('.document-history')!;
  const entry = find('Saved application packets'), lookup = section.querySelector('input')!;
  expect(section.querySelectorAll('button').item(section.querySelectorAll('button').length - 1)).toBe(entry);
  expect(section.querySelectorAll('li')).toHaveLength(state === 'earlier review' ? 1 : 0);
  expect(call.mock.calls.map(([command]) => command)).toEqual(['list_campaign_materials']);
  lookup.value = 'part of an unfinished lookup';
  lookup.setSelectionRange(3, 10, 'backward');
  entry.focus();
  document.documentElement.scrollTop = 317;
  entry.click();
  await settle();
  expect(section.hidden && section.inert).toBe(true);
  expect(document.activeElement?.textContent).toBe('Saved application packets');
  expect(call).toHaveBeenLastCalledWith('list_campaign_document_packets', { input: { goalId, before: null } });
  document.documentElement.scrollTop = 28;
  entry.click();
  find('Back to document review history').click();
  expect(document.activeElement).toBe(entry);
  expect(section.hidden || section.inert).toBe(false);
  expect(document.documentElement.scrollTop).toBe(317);
  expect(section.querySelector('input')).toBe(lookup);
  expect([lookup.value, lookup.selectionStart, lookup.selectionEnd, lookup.selectionDirection])
    .toEqual(['part of an unfinished lookup', 3, 10, 'backward']);
  expect(back).not.toHaveBeenCalled();
  find('Back to goal').click();
  expect(back).toHaveBeenCalledTimes(1);
  expect(call).toHaveBeenCalledTimes(2);
  history.dispose();
  document.documentElement.scrollTop = 0;
});

it('does not orphan a history read or return from a disposed packet visit', async () => {
  const host = document.body.appendChild(document.createElement('main')), back = vi.fn();
  let finishHistory!: () => void, finishPackets!: () => void;
  const call = vi.fn((command: string) => new Promise<unknown>(resolve => {
    if (command === 'list_campaign_materials') finishHistory = () => resolve({ reviews: [], nextBefore: null });
    else if (command === 'list_campaign_document_packets') finishPackets = () => resolve({ packets: [], nextBefore: null });
  }));
  const history = mountGoalMaterialHistory(host, goalId, back, call);
  const entry = find('Saved application packets');
  entry.focus(); entry.click();
  expect(call).toHaveBeenCalledTimes(1);
  expect(document.activeElement).toBe(entry);
  expect(host.textContent).toContain('Wait for the current review');
  finishHistory(); await settle();
  entry.click();
  const staleBack = find('Back to document review history');
  expect(call).toHaveBeenCalledTimes(2);
  history.dispose();
  const next = host.appendChild(document.createElement('button'));
  next.textContent = 'Other goal'; next.focus();
  finishPackets(); staleBack.click(); await settle();
  expect(host.textContent).toBe('Other goal');
  expect(document.activeElement).toBe(next);
  expect(back).not.toHaveBeenCalled();
  expect(call).toHaveBeenCalledTimes(2);
});
