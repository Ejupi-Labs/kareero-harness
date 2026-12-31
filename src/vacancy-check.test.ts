// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { createVacancyCheckAdapter, mountVacancyCheck, type VacancyCheck, type VacancyCheckAdapter } from './vacancy-check';
import { lostRepliesPauseText } from './local-campaign-run-settings';

const reference = { campaignId: 'campaign', assessmentId: 'assessment' };
const old: VacancyCheck = {
  checkedAt: 1_700_000_000, recent: false, found: null,
  host: 'boards-api.greenhouse.io', sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/1',
};
const settle = () => new Promise(resolve => setTimeout(resolve));

function mount(adapter: VacancyCheckAdapter, initial?: VacancyCheck, onResult?: (check: VacancyCheck) => void) {
  const view = mountVacancyCheck(document, reference, { adapter, initial, onResult });
  document.body.replaceChildren(view.element);
  return view;
}
const button = () => document.querySelector('button')!;

describe('vacancy check', () => {
  it('shows the last check and what a press contacts before the press', async () => {
    const check = vi.fn(async () => ({ ...old, checkedAt: 1_800_000_000, recent: true, result: 'unchanged' as const }));
    const onResult = vi.fn();
    mount({ read: vi.fn(), check }, old, onResult);
    expect(document.body.textContent).toContain('Last checked ');
    expect(document.body.textContent).toContain('less than 24 hours old');
    expect(document.body.textContent).toContain(
      'reads the official posting from boards-api.greenhouse.io. It does not search and costs nothing.');
    expect(check).not.toHaveBeenCalled();
    button().click();
    button().click();
    await settle();
    expect(check).toHaveBeenCalledTimes(1);
    expect(check).toHaveBeenCalledWith(reference);
    expect(document.body.textContent).toContain('The posting is unchanged.');
    expect(document.body.textContent).not.toContain('Check it again before you send.');
    expect(onResult).toHaveBeenCalledTimes(1);
  });

  it('says why a changed or closed posting is not sent for', () => {
    for (const [found, reason] of [['changed', 'changed since Kareero read it'], ['closed', 'no longer lists this posting']] as const) {
      mount({ read: vi.fn(), check: vi.fn() }, { ...old, found });
      expect(document.body.textContent).toContain(reason);
      expect(document.body.textContent).toContain(old.sourceUrl);
    }
  });

  it('names the next step for a closed posting and offers no check of a replaced result', () => {
    mount({ read: vi.fn(), check: vi.fn() }, { ...old, found: 'closed' });
    expect(document.body.textContent).toContain('It may have moved to another address: search again');
    mount({ read: vi.fn(), check: vi.fn() }, { ...old, replaced: true });
    expect(document.body.textContent).toContain('A newer read of this posting replaced this saved result');
    expect(document.body.textContent).not.toContain('Check it again before you send');
    expect(button().hidden).toBe(true);
  });

  it('names a newer read before an earlier changed or closed answer', () => {
    for (const found of ['changed', 'closed'] as const) {
      mount({ read: vi.fn(), check: vi.fn() }, { ...old, found, replaced: true });
      expect(document.body.textContent).toContain('A newer read of this posting replaced this saved result');
      expect(document.body.textContent).not.toContain('search again');
      expect(button().hidden).toBe(true);
    }
  });

  it('tells the person what to do where Kareero has no reader', () => {
    mount({ read: vi.fn(), check: vi.fn() }, { ...old, host: null });
    expect(document.body.textContent).toContain('Kareero cannot check this vacancy itself. Open the posting');
    expect(button().hidden).toBe(true);
  });

  it('keeps the earlier check when the source cannot be confirmed', async () => {
    const onResult = vi.fn();
    mount({ read: vi.fn(), check: async () => ({ ...old, result: 'unconfirmed' }) }, old, onResult);
    button().click();
    await settle();
    expect(document.body.textContent).toContain('Nothing was changed.');
    expect(onResult).not.toHaveBeenCalled();
  });

  it('reads the saved check through the native command and refuses a reply it does not know', async () => {
    const call = vi.fn(async () => old as never);
    mount(createVacancyCheckAdapter(call));
    await settle();
    expect(call).toHaveBeenCalledWith('read_vacancy_check', reference);
    expect(button().hidden).toBe(false);
    mount(createVacancyCheckAdapter(async () => ({ checkedAt: 'yesterday' }) as never));
    await settle();
    expect(document.body.textContent).toContain('could not read when this vacancy was last checked');
    expect(button().hidden).toBe(true);
  });
});

describe('pause after lost replies', () => {
  const later = Math.floor(Date.now() / 1000) + 3600;
  it('offers Resume campaign only for what it still does', () => {
    expect(lostRepliesPauseText({ expiresAt: later, maxRuns: 5 }, 3)).toContain('then choose Resume campaign.');
    expect(lostRepliesPauseText({ expiresAt: later, maxRuns: 3 }, 3)).toContain('Resume campaign starts no search');
    const expired = lostRepliesPauseText({ expiresAt: 1, maxRuns: 5 }, 3);
    expect(expired).toContain('This plan has expired, so no further search runs under it.');
    expect(expired).not.toContain('Resume campaign');
    expect(expired).toContain('Candidate processing and automatic sending under this plan wait too.');
  });
});

it('names the replacement in its answer and moves the focus to the reason when the button goes', async () => {
  const saved = { checkedAt: 1_700_000_000, recent: false, found: null,
    host: 'boards-api.greenhouse.io', sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/1' };
  const announce = vi.fn();
  const box = mountVacancyCheck(document, { campaignId: 'campaign', assessmentId: 'assessment' }, {
    initial: saved, announce,
    adapter: { read: vi.fn(), check: vi.fn(async () => ({ ...saved, found: 'unchanged' as const, replaced: true, result: 'unchanged' as const })) },
  });
  document.body.append(box.element);
  const press = box.element.querySelector('button')!;
  press.focus(); press.click();
  await vi.waitFor(() => expect(press.hidden).toBe(true));
  expect(announce).toHaveBeenLastCalledWith('The posting is unchanged. A newer read of this posting replaced this saved result.');
  expect(document.activeElement?.textContent).toContain('A newer read of this posting replaced this saved result');
  expect(document.activeElement).not.toBe(press);
});
