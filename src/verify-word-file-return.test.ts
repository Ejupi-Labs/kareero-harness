// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { createGoalAdapter, type Invoke } from './local-goals';
import { mountApp } from './main';
import { openPersonGoal } from './retained-search-entry';

const goal = '00000000-0000-4000-8000-000000000203';
const createdAt = '2026-12-01T10:20:30.000Z';
type Phase = 'direct' | 'agent';
type Visit = {
  inspect(): {
    phase: Phase;
    failed: boolean;
    firstRefusal: string | null;
    calls: string[];
    identity: Record<string, unknown>;
    draftReads: number;
    reviews: number;
    saves: number;
    checks: number;
    outcome: string;
  };
};
interface Bridge {
  __TAURI_INTERNALS__: { invoke: Invoke };
  __TAURI_EVENT_PLUGIN_INTERNALS__: object;
  wordVisit: Visit;
}

async function start(phase: Phase) {
  // Use exactly the controlled command peer loaded by the WebKit visitor.
  // Its non-configurable properties must belong to a fresh object on every visit.
  const sandbox = { wordVisitPhase: phase };
  const load = import.meta.glob('../tests/word-file-return/peer.js');
  vi.resetModules();
  vi.stubGlobal('window', sandbox);
  try {
    await load['../tests/word-file-return/peer.js']();
  } finally {
    vi.unstubAllGlobals();
  }
  const peer = sandbox as unknown as Bridge;
  expect(peer.wordVisit.inspect()).toMatchObject({ phase, failed: false, calls: [] });
  return peer;
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.replaceChildren();
  localStorage.clear();
});

it('rejects the original whole-second fixture in both production readers', async () => {
  const recentGoal = { id: goal, title: 'Review my application', createdAt: '2026-12-01T10:20:30Z' };
  const call: Invoke = async (command) => command === 'get_today'
    ? { recentGoal } : { goal: { ...recentGoal, aim: null }, entry: null };
  expect(await createGoalAdapter(call).today()).toEqual({ ok: false, code: 'store_unavailable' });
  await expect(openPersonGoal(goal, call).goal).rejects.toThrow('Unrecognized saved goal');
});

it('accepts the same saved instant and original identity across both goal entries', async () => {
  for (const phase of ['direct', 'agent'] as const) {
    const peer = await start(phase);
    const call = peer.__TAURI_INTERNALS__.invoke;
    expect(await createGoalAdapter(call).today()).toEqual({
      ok: true, value: { id: goal, title: 'Review my application', createdAt },
    });
    await expect(openPersonGoal(goal, call).goal).resolves.toEqual({
      id: goal, title: 'Review my application', aim: null, createdAt,
    });
    expect(peer.wordVisit.inspect()).toMatchObject({ failed: false, calls: ['get_today', 'open_saved_goal_entry'] });
  }
});

async function visit(phase: Phase) {
  const peer = await start(phase);
  vi.stubGlobal('__TAURI_INTERNALS__', peer.__TAURI_INTERNALS__);
  vi.stubGlobal('__TAURI_EVENT_PLUGIN_INTERNALS__', peer.__TAURI_EVENT_PLUGIN_INTERNALS__);
  const root = document.createElement('div');
  root.id = 'app';
  document.body.append(root);
  const app = mountApp(root);
  const state = () => peer.wordVisit.inspect();
  const read = async (selector: string, label?: string) => {
    for (let turn = 0; turn < 30; turn++) {
      const current = state();
      if (current.failed) throw new Error(phase + ' ' + current.firstRefusal + ' after ' + current.calls.join(', '));
      const matches = Array.from(root.querySelectorAll<HTMLElement>(selector)).filter(node =>
        !node.closest('[hidden]') && (!label || node.textContent?.trim() === label));
      if (matches.length === 1 && !matches[0].matches(':disabled, [aria-disabled="true"]')) return matches[0];
      await new Promise(resolve => setTimeout(resolve, 5));
    }
    throw new Error([phase, selector, label, state().calls.join(', '),
      ...Array.from(root.querySelectorAll('button:not([hidden]), [role="alert"]'), el => el.textContent?.trim())].join(' | '));
  };
  const press = async (label: string, selector = 'button') => {
    const action = await read(selector, label);
    action.focus();
    expect(document.activeElement).toBe(action);
    action.click();
  };
  const cv = (key: string) => '[data-cv-focus="' + key + '"]';
  try {
    await read('#main-content h1', 'Today');
    const recent = '#main-content button[data-action="open-recent"][data-goal-id="' + goal + '"]';
    expect((await read(recent, 'Open goal')).getAttribute('aria-label')).toBe('Open goal, Review my application, Most recent goal');
    await press('Open goal', recent);
    await read('#main-content h1', 'Review my application');
    if (phase === 'agent') {
      await press('Open agent session', '[data-action="open-agent"]');
      await press('Review campaign documents');
      await press('Warehouse role · Synthetic employer · Publication greenhouse / sample / 42');
    } else {
      await press('Prepare application');
      await press('Review documents for this vacancy');
    }
    await press('Prepare a document from confirmed facts', '[data-packet-focus="prepare-material"]');
    await press('Open saved CV draft');
    await read(cv('heading'), 'Campaign CV draft');
    expect(root.textContent).toContain('Recorded each delivery before dispatch.');
    expect(state()).toMatchObject({ phase, failed: false, draftReads: 2, reviews: 0, saves: 0, checks: 0 });
    if (phase === 'direct') {
      await press('Review CV file', cv('present-file'));
      const note = await read('[data-cv-text="reviewed-revision"]', 'Reviewed revision 2. File not yet saved.');
      const submit = await read(cv('save-file'), 'Save this document');
      expect(note.id).toBe('campaign-cv-reviewed-revision');
      expect(submit.id).toBe('campaign-cv-save-document');
      expect(submit.getAttribute('aria-labelledby')).toBe(submit.id + ' ' + note.id);
      expect(submit.parentElement).toBe(note.parentElement);
      await press('Save this document', cv('save-file'));
      const message = 'This file save is unconfirmed. Check this file save for its receipt.';
      const feedback = await read('#campaign-cv-file-recovery-status', message);
      const check = await read(cv('file-check'), 'Check this file save');
      expect(check.getAttribute('aria-describedby')).toBe(feedback.id);
      expect(feedback.parentElement).toBe(check.parentElement);
      expect(state()).toMatchObject({ failed: false, reviews: 1, saves: 1, checks: 0, outcome: 'save-unknown' });
    } else {
      await read(cv('file-held'), 'CV file save unconfirmed');
      expect(root.textContent).toContain('An earlier file save is unconfirmed.');
      const check = await read(cv('file-check'), 'Check this file save');
      expect(check.getAttribute('aria-describedby')).toBe('campaign-cv-file-recovery-status');
      await read('#campaign-cv-file-recovery-status', 'Revision 2. Check the original file save.');
      await press('Check this file save', cv('file-check'));
      const saved = await read(cv('file-saved'));
      expect(saved.textContent).toContain('CV variant.docx');
      expect(saved.textContent).toContain('00000000-0000-4000-8000-000000000851');
      expect(saved.textContent).toContain('Revision 2 · 2310 bytes');
      expect(state()).toMatchObject({ failed: false, reviews: 0, saves: 0, checks: 1, outcome: 'check-confirmed' });
    }
    return state().identity;
  } finally {
    app.dispose();
    root.remove();
    await new Promise(resolve => setTimeout(resolve, 0));
    vi.unstubAllGlobals();
  }
}

it('opens the same authored operation in two separate production sessions', async () => {
  const descriptor = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'scrollIntoView');
  Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: vi.fn() });
  try {
    const producer = await visit('direct');
    expect(Object.keys(producer)).toHaveLength(8);
    expect(await visit('agent')).toEqual(producer);
  } finally {
    if (descriptor) Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', descriptor);
    else Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView');
  }
});
