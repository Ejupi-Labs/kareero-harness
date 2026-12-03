// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountLocalSearchSchedule } from './local-search-schedule';

const goal = { id: '5be14fe5-1bd0-40dd-a06c-a9e1edd31c8e', title: 'Research' };
const grantId = '9be14fe5-1bd0-40dd-a06c-a9e1edd31c8e';
const empty = { goalId: goal.id, grant: null, attempts: [], findings: [] };
const wait = () => new Promise<void>((r) => setTimeout(r, 5));
const clean: (() => void)[] = [];
afterEach(() => {
  while (clean.length) clean.pop()!();
  document.body.replaceChildren();
});
function setup(call: (name: string, args: Record<string, unknown>) => Promise<unknown>) {
  const box = document.createElement('section');
  document.body.append(box);
  const control = mountLocalSearchSchedule(box, goal, call);
  clean.push(control.dispose);
  function button(text: string) {
    const b = [...box.querySelectorAll('button')].find((x) => x.textContent === text);
    if (!b) throw Error('Missing button ' + text);
    return b;
  }
  const click = async (text: string) => {
    button(text).click();
    await wait();
  };
  const open = async () => {
    box.querySelector('details')!.open = true;
    await wait();
  };
  return { box, open, click, button };
}
describe('Local search schedule', () => {
  it('reviews the exact goal, source, interval and cap before granting, then enables separately', async () => {
    let grant: Record<string, unknown> | null = null;
    let prepared: Record<string, unknown> = {};
    const call = vi.fn(async (cmd: string, args: Record<string, unknown>) => {
      if (cmd === 'get_local_search_schedule') return { ...empty, grant };
      if (cmd === 'prepare_local_search_grant') {
        const c = args.input as Record<string, unknown>;
        expect(c.scope).toBe('goal_saved_listings');
        expect(c.goalId).toBe(goal.id);
        prepared = c;
        return { input: c, reviewId: grantId, goalTitle: goal.title };
      }
      if (cmd === 'dismiss_local_search_grant') return true;
      if (cmd === 'grant_local_search') {
        expect(args.input).toEqual({ goalId: goal.id, grantId: prepared.grantId, reviewId: grantId });
        grant = { ...prepared, id: prepared.grantId, status: 'granted', used: 0, nextDue: null, revision: 1 };
        return;
      }
      if (cmd === 'change_local_search_schedule') {
        expect(args.change).toBe('enable');
        grant = { ...grant, status: 'enabled', revision: 2 };
        return;
      }
      throw Error(cmd);
    });
    const ui = setup(call);
    expect(call).not.toHaveBeenCalled();
    await ui.open();
    await ui.click('Set up local search');
    const fields = ui.box.querySelectorAll('input');
    expect(document.activeElement).toBe(fields[0]);
    fields[0].value = 'field research';
    fields[1].value = '4';
    ui.box.querySelector('select')!.value = '15';
    await ui.click('Review local search');
    expect(ui.box.textContent).toContain('Goal: Research');
    expect(ui.box.textContent).toContain('browser listings already attached');
    expect(ui.box.textContent).toContain('Every 15 minutes when enabled · Maximum 4 attempts.');
    expect(call.mock.calls.map((c) => c[0])).toEqual([
      'get_local_search_schedule',
      'prepare_local_search_grant',
    ]);
    expect(document.activeElement).toBe(ui.button('Grant local search'));
    await ui.click('Edit settings');
    expect(call.mock.calls.filter((c) => c[0] === 'grant_local_search')).toHaveLength(0);
    ui.box.querySelector('input')!.value = 'coastal research';
    await ui.click('Review local search');
    const accept = ui.button('Grant local search');
    accept.click();
    accept.click();
    await wait();
    expect(call.mock.calls.filter((c) => c[0] === 'grant_local_search')).toHaveLength(1);
    expect(grant).toMatchObject({ terms: 'coastal research', intervalMinutes: 15, attemptCap: 4 });
    expect(ui.box.textContent).toContain('recurrence off');
    expect(call.mock.calls.some((c) => c[0] === 'change_local_search_schedule')).toBe(false);
    await ui.click('Enable recurring search');
    expect(ui.box.textContent).toContain('Recurring search on');
  });
  it('renders the observed source/time and incomplete or failed attempts truthfully', async () => {
    const call = vi.fn(async () => ({
      ...empty,
      grant: {
        id: grantId,
        goalId: goal.id,
        status: 'paused',
        revision: 3,
        terms: 'research',
        attemptCap: 5,
        used: 2,
        intervalMinutes: 60,
        nextDue: null,
      },
      attempts: [
        { terms: 'research', trigger: 'scheduled', status: 'reserved', started: 1800000000, newCount: 0 },
        {
          terms: 'research',
          trigger: 'manual',
          status: 'source_unavailable',
          started: 1800000150,
          newCount: 0,
        },
      ],
      findings: [
        {
          terms: 'research',
          discoveredAt: 1800000000,
          listing: {
            title: 'Coastal research',
            source: 'Panta · Original publisher',
            originalUrl: 'https://example.test/a',
            observedAt: '2026-11-30T12:00:00Z',
          },
        },
      ],
    }));
    const ui = setup(call);
    await ui.open();
    expect(ui.box.textContent).toContain('Original publisher');
    expect(ui.box.textContent).toContain('2026-11-30T12:00:00Z');
    expect(ui.box.textContent).toContain('completion unconfirmed');
    expect(ui.box.textContent).toContain('Could not read all local sources');
    expect(ui.box.textContent).not.toContain('Check now');
    expect(ui.button('Resume recurring search')).toBeDefined();
  });
  it('keeps a failed explicit check bound to its request on retry and rejects a different goal response', async () => {
    const grant = {
      id: grantId,
      goalId: goal.id,
      status: 'enabled',
      revision: 1,
      terms: 'research',
      attemptCap: 4,
      used: 1,
      nextDue: null,
      intervalMinutes: 15,
    };
    const requests: Record<string, unknown>[] = [];
    let mismatch = false;
    const call = vi.fn(async (cmd: string, args: Record<string, unknown>) => {
      if (cmd === 'check_saved_listings') {
        requests.push(args);
        if (requests.length === 1) throw Error();
        return;
      }
      return { ...empty, goalId: mismatch ? grantId : goal.id, grant };
    });
    const ui = setup(call);
    await ui.open();
    await ui.click('Check now');
    await ui.click('Check previous attempt');
    expect(requests).toHaveLength(2);
    expect(requests[0]).toEqual(requests[1]);
    mismatch = true;
    await ui.click('Read saved status');
    expect(ui.box.textContent).not.toContain('Check now');
  });
});
