import { invoke } from '@tauri-apps/api/core';
import type { Invoke } from './local-goals';
import { revealWorkspaceControl } from './workspace-focus';
import './local-letter-model-test.css';

const phases = {
  checking: 'Checking the installation…',
  loading: 'Loading Qwen3 4B…',
  verifying: 'Verifying model settings…',
  stopping: 'Stopping the test…',
};
const results = {
  passed: 'Qwen3 4B loaded with 8,192 tokens of context and stopped. Letter drafting remains unverified.',
  missing: 'Files are missing. Check the installation instructions.',
  unrecognized: 'Files don’t match. Check the model and runtime versions.',
  memory: 'Not enough memory. Close other apps to free at least 7 GiB.',
  isolation: 'Isolation unavailable. Check Linux user services and resource limits.',
  busy: 'Another test is active. Wait for it to finish.',
  startup: 'Qwen3 couldn’t start. Check the Linux ARM64 installation.',
  incompatible: 'Live settings differ. Check the supported runtime and model.',
  cancelled: 'Test cancelled. You can keep writing manually.',
  timeout: 'The test timed out. Check available memory and CPU.',
  unconfirmed: 'Shutdown unconfirmed. Don’t restart the test. Check running processes.',
};
type Status = keyof typeof phases | keyof typeof results;
type Action = 'start' | 'status' | 'stop';
type Visit = {
  visitId: string;
  operationId?: string;
  phase: keyof typeof phases;
  stopping: boolean;
  cancellationConfirmed: boolean;
  retired: boolean;
  serial: number;
  expires: number;
  timer?: ReturnType<typeof setTimeout>;
};
const uuid = (value: unknown): value is string => typeof value === 'string' &&
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value);

function reply(value: unknown, visit: Visit, action: Action) {
  if (!value || typeof value !== 'object' || Array.isArray(value) ||
      Object.keys(value).sort().join(',') !== 'operationId,status,version,visitId') return null;
  const {version, visitId, operationId, status} = value as Record<string, unknown>;
  if (version !== 1 || visitId !== visit.visitId || typeof status !== 'string' ||
      !(Object.hasOwn(phases, status) || Object.hasOwn(results, status))) return null;
  if (visit.operationId && operationId !== visit.operationId) return null;
  // Stop can race a normal terminal result. Once Stop acknowledges cancellation
  // the registry can only report continued teardown, cancellation or expiry.
  if (visit.cancellationConfirmed && !['stopping', 'cancelled', 'timeout', 'unconfirmed'].includes(status)) return null;
  if (action === 'stop' && !visit.operationId) {
    if (operationId === null && status === 'cancelled') return {operationId, status} as const;
    if (status !== 'stopping') return null;
  }
  if (operationId === null) {
    if (action !== 'start' || !['busy', 'unconfirmed', 'cancelled'].includes(status)) return null;
  } else if (!uuid(operationId)) return null;
  if (Object.hasOwn(phases, status)) {
    const order = Object.keys(phases);
    if (order.indexOf(status) < order.indexOf(visit.phase)) return null;
  }
  return {operationId, status: status as Status};
}

function overlaps(element: HTMLElement) {
  const selection = element.ownerDocument.getSelection();
  if (!selection || selection.isCollapsed) return false;
  for (let i = 0; i < selection.rangeCount; i++) {
    if (selection.getRangeAt(i).intersectsNode(element)) return true;
  }
  return false;
}

export function createLocalLetterModelTest(
  call: Invoke = (name, args) => invoke(name, args),
  makeId: () => string = () => crypto.randomUUID(),
) {
  const issued = new Set<string>();
  let detach: (() => void) | undefined;
  // A new Settings mount cannot establish that an uncertain worker stopped.
  let uncertain = false;
  let section: HTMLElement | undefined;
  let active: Visit | undefined;
  let update: ((state: Status | null) => void) | undefined;

  function finish(state: keyof typeof results) {
    const retired = active?.retired;
    clearTimeout(active?.timer);
    active = undefined;
    uncertain = state === 'unconfirmed';
    update?.(retired && !uncertain ? null : state);
  }

  // Requests and deadlines belong to this window. A replacement view only
  // observes shutdown and cannot take over an abandoned operation.
  function request(visit: Visit, action: Action) {
    clearTimeout(visit.timer);
    const serial = ++visit.serial;
    if (action === 'stop') {
      visit.stopping = true;
      visit.phase = 'stopping';
      update?.('stopping');
    }
    const current = () => active === visit && visit.serial === serial;
    function lost() {
      if (!current()) return;
      if (visit.stopping) finish('unconfirmed');
      else request(visit, 'stop');
    }
    const input = {version: 1, action, visitId: visit.visitId,
      ...(visit.operationId ? {operationId: visit.operationId} : {})};
    const now = performance.now();
    const deadline = Math.min(now + 5_000, visit.expires);
    visit.timer = setTimeout(lost, Math.max(0, Math.ceil(deadline - now)));
    try {
      void call('test_local_letter_model', {input}).then(raw => {
        if (!current()) return;
        if (performance.now() >= deadline) return lost();
        clearTimeout(visit.timer);
        const answer = reply(raw, visit, action);
        if (!answer) return lost();
        if (answer.operationId) visit.operationId = answer.operationId;
        if (!Object.hasOwn(phases, answer.status)) {
          finish(answer.status as keyof typeof results);
          return;
        }
        visit.phase = answer.status as keyof typeof phases;
        if (action === 'stop') visit.cancellationConfirmed = true;
        update?.(visit.phase);
        visit.timer = setTimeout(() => {
          if (!current()) return;
          if (performance.now() >= visit.expires || (visit.retired && !visit.cancellationConfirmed)) return lost();
          request(visit, 'status');
        }, Math.min(500, Math.ceil(visit.expires - performance.now())));
      }).catch(lost);
    } catch { lost(); }
  }

  function unmount() {
    detach?.();
    detach = undefined;
    section?.remove();
    section = undefined;
  }

  function mount(root: HTMLElement) {
    if (section) unmount();
    const doc = root.ownerDocument;
    const lifetime = new AbortController();
    const {signal} = lifetime;
    const panel = doc.createElement('section');
    section = panel;
    panel.className = 'letter-model-test';
    panel.setAttribute('aria-labelledby', 'letter-model-heading');
    panel.innerHTML = `<h3 id="letter-model-heading">Try Qwen3 4B for cover letters</h3>
      <p id="letter-model-notice">Loads local files in isolation, uses up to 5 GiB of memory and stops automatically.
        No applicant text or saved server is used.</p>
      <details>
        <summary>Installation instructions</summary>
        <p>On Linux ARM64, allow 7 GiB of free memory. Create <code>letter-models/qwen3-4b</code>
          inside Kareero’s local data folder, usually <code>~/.local/share/com.ejupilabs.kareero</code>.</p>
        <p>Place <code>Qwen3-4B-Q4_K_M.gguf</code> and the extracted <code>llama-b12648</code> folder
          from the llama.cpp Ubuntu ARM64 build there. Kareero won’t download these files.</p>
      </details>
      <div class="letter-model-controls">
        <button type="button" class="button button-secondary" aria-describedby="letter-model-notice">Test Qwen3 on this computer</button>
        <button type="button" class="button button-secondary" hidden>Stop test</button>
        <div class="letter-model-answer"><p role="status" aria-live="polite" aria-atomic="true"></p></div>
      </div>`;
    const [start, stop] = panel.querySelectorAll('button');
    const status = panel.querySelector<HTMLElement>('[role="status"]')!;
    const held = new Set<string>();
    const gestures = new Map<HTMLButtonElement, Visit | undefined | null>();
    let message = '';

    function publish() {
      if (!signal.aborted && status.textContent !== message && !overlaps(status)) status.textContent = message;
    }
    function display(state: Status | null) {
      message = state === null ? '' : state in phases ? phases[state as keyof typeof phases] : results[state as keyof typeof results];
      start.setAttribute('aria-disabled', String(!!active || uncertain));
      stop.hidden = (!active || active.retired) && doc.activeElement !== stop;
      stop.setAttribute('aria-disabled', String(!active || active.stopping || active.phase === 'stopping'));
      publish();
    }
    function reveal(button: HTMLButtonElement, measure: boolean) {
      if (doc.getSelection()?.isCollapsed === false || !doc.hasFocus()) return;
      if (!measure) {
        revealWorkspaceControl(button, message ? status : panel.querySelector('#letter-model-notice'));
        return;
      }
      // Measure real wrapping at the current text scale only during the gesture.
      const samples = Object.values({...phases, ...results}).map(text => {
        const sample = doc.createElement('p');
        sample.setAttribute('aria-hidden', 'true');
        sample.textContent = text;
        return sample;
      });
      status.after(...samples);
      try { revealWorkspaceControl(button, status.parentElement); }
      finally { samples.forEach(sample => sample.remove()); }
    }

    function leave() {
      if (signal.aborted) return;
      lifetime.abort();
      update = undefined;
      if (!active) return;
      active.retired = true;
      if (!active.stopping) request(active, 'stop');
    }
    update = display;
    display(uncertain ? 'unconfirmed' : active ? 'stopping' : null);
    detach = leave;
    doc.defaultView?.addEventListener('pagehide', leave, {signal});
    doc.addEventListener('selectionchange', publish, {signal});
    doc.addEventListener('pointerup', publish, {signal});
    doc.addEventListener('pointercancel', publish, {signal});

    const key = (event: KeyboardEvent) => event.code || (event.location === 3 ? 'NumpadEnter' : event.key);
    doc.defaultView?.addEventListener('keyup', event => held.delete(key(event)), {capture: true, signal});
    doc.defaultView?.addEventListener('blur', () => held.clear(), {signal});
    for (const button of [start, stop]) {
      button.addEventListener('focus', () => reveal(button, !!active), {signal});
      button.addEventListener('pointerdown', () => gestures.set(button, active), {signal});
      button.addEventListener('pointercancel', () => gestures.delete(button), {signal});
      button.addEventListener('keydown', event => {
        if (event.key !== 'Enter' && event.key !== ' ') return;
        if (event.repeat || held.has(key(event)) || button.getAttribute('aria-disabled') === 'true') {
          event.preventDefault();
          gestures.set(button, null);
        } else gestures.set(button, active);
        held.add(key(event));
      }, {signal});
    }
    function accepts(button: HTMLButtonElement, event: MouseEvent) {
      const current = !gestures.has(button) || gestures.get(button) === active;
      gestures.delete(button);
      return current && event.detail <= 1 && root.contains(panel) && panel.isConnected;
    }
    start.addEventListener('click', event => {
      if (!accepts(start, event) || active || uncertain) return;
      let visitId: string;
      try { visitId = makeId(); }
      catch { return finish('startup'); }
      if (!uuid(visitId) || issued.has(visitId)) return finish('startup');
      issued.add(visitId);
      active = {visitId, phase: 'checking', stopping: false, cancellationConfirmed: false, retired: false,
        serial: 0, expires: performance.now() + 240_000};
      display('checking');
      reveal(start, true);
      request(active, 'start');
    }, {signal});
    stop.addEventListener('blur', () => { if (!active) stop.hidden = true; }, {signal});
    stop.addEventListener('click', event => {
      if (!accepts(stop, event) || !active || active.stopping || active.phase === 'stopping') return;
      request(active, 'stop');
      reveal(stop, true);
    }, {signal});
  }

  return {
    mount,
    render(root: HTMLElement) {
      if (section && !root.contains(section)) root.querySelector('#connection-local-model')?.parentElement?.append(section);
    },
    unmount,
  };
}
