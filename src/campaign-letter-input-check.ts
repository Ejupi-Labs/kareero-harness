import './campaign-letter-input-check.css';
import type { MaterialRequest } from './campaign-reviewed-material';
import type { PacketPublication } from './campaign-packet-row';
import { localLetterLanguage } from './campaign-local-letter';
import { trackCheckReturn } from './return-from-focused-check';
import { revealWorkspaceControl } from './workspace-focus';

export type CheckLetterInputs = (request: MaterialRequest, publication: PacketPublication) => Promise<unknown>;

const guidance = {
  applicant_unavailable: 'Check the active applicant in this workspace, then try again.',
  source_unavailable: 'Kareero could not check the saved sources. Return to this letter and check again.',
  source_changed: 'A source has changed. Reopen this job and choose the current facts and excerpt.',
  ambiguous_excerpt: 'These words appear more than once. Include enough surrounding text to identify one passage.',
  fact_count: 'Choose up to 8 confirmed facts for a model draft.',
  fact_size: 'A contribution exceeds 2,000 bytes. Choose a shorter confirmed fact.',
  excerpt_size: 'Choose a shorter excerpt of up to 2,400 bytes.',
  vacancy_size: 'The job title and employer exceed 4,096 bytes. You can still review the letter without a model.',
  selection_size: 'Choose fewer facts or a shorter excerpt to fit 12,288 bytes.',
};

const pending = 'Checking sources on this device…';

function countMessage(factCount: number, selectedBytes: number) {
  const total = selectedBytes.toLocaleString('en-US');
  return factCount + (factCount === 1 ? ' confirmed fact' : ' confirmed facts') +
    ' · ' + total + ' of 12,288 UTF-8 bytes. Text fits. Model, full request and token limit still unchecked.';
}

function explain(value: unknown, chosen: MaterialRequest) {
  const unknown = guidance.source_unavailable;
  if (!value || typeof value !== 'object' || Array.isArray(value)) return unknown;
  const reply = value as Record<string, unknown>;
  if (!Object.hasOwn(reply, 'status') || typeof reply.status !== 'string') return unknown;
  const keys = Object.keys(reply);
  if (reply.status !== 'checked') {
    return keys.length === 1 && Object.hasOwn(guidance, reply.status)
      ? guidance[reply.status as keyof typeof guidance] : unknown;
  }
  const { factCount, selectedBytes } = reply;
  if (keys.length !== 3 || !keys.includes('factCount') || !keys.includes('selectedBytes') ||
      factCount !== chosen.facts.length || factCount < 1 || factCount > 8 ||
      typeof selectedBytes !== 'number' || !Number.isSafeInteger(selectedBytes) || selectedBytes > 12_288) return unknown;
  const encode = new TextEncoder();
  const facts = chosen.facts.map(fact => encode.encode(fact.wording).length);
  const excerpt = encode.encode(chosen.narrative?.excerpt ?? '').length;
  const vacancy = selectedBytes - excerpt - facts.reduce((sum, length) => sum + length, 0);
  if (facts.some(length => length < 1 || length > 2_000) || excerpt > 2_400 || vacancy < 1 || vacancy > 4_096) return unknown;
  return countMessage(factCount, selectedBytes);
}

type CheckOptions = {
  publication: PacketPublication;
  request: () => MaterialRequest;
  eligible: () => boolean;
  current: (choice: MaterialRequest) => boolean;
  read: CheckLetterInputs;
  describeId: string;
};

/** A source read owns only this visit to the choices. It cannot authorize a draft. */
export function createLetterInputCheck(doc: Document, options: CheckOptions) {
  const panel = doc.createElement('section');
  panel.className = 'letter-input-check';
  const description = doc.createElement('p');
  description.id = options.describeId;
  description.textContent = 'Counts original contributions, the selected excerpt, job title and employer. No model is contacted.';
  const check = doc.createElement('button');
  check.type = 'button';
  check.className = 'button button-secondary';
  check.dataset.materialFocus = 'check-letter-inputs';
  check.textContent = 'Check model draft inputs';
  check.setAttribute('aria-describedby', description.id);
  const status = doc.createElement('p');
  status.id = description.id + '-status';
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  panel.append(description, check, status);

  const lifetime = new AbortController();
  const signal = lifetime.signal;
  const held = new Set<string>();
  const code = (key: KeyboardEvent) => key.code === 'NumpadEnter' ||
    key.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD ? 'NumpadEnter' : 'Enter';
  check.onkeydown = event => {
    if (event.key === 'Enter') {
      if (event.repeat || held.has(code(event))) event.preventDefault();
      else if (!event.isComposing && !event.defaultPrevented) held.add(code(event));
    } else if (event.repeat && event.key === ' ') event.preventDefault();
  };
  doc.defaultView?.addEventListener('keyup', event => {
    if (event.key === 'Enter') held.delete(code(event));
  }, { capture: true, signal });
  doc.defaultView?.addEventListener('blur', () => held.clear(), { signal });

  let version = 0;
  let checking = false;
  const owns = () => !signal.aborted && panel.isConnected && panel.contains(check) && panel.contains(status)
    && !panel.closest('[hidden], [inert], [aria-hidden="true"]');
  let returnChoice: MaterialRequest | undefined;
  const keyboard = trackCheckReturn(check, () => {
    const review = panel.previousElementSibling;
    return panel.parentElement?.matches('.material-choices') && panel.firstElementChild === description &&
      check.previousElementSibling === description && review instanceof HTMLButtonElement &&
      review.type === 'button' && review.dataset.materialFocus === 'review' ? review : null;
  }, () => owns() && !checking && !!returnChoice && options.eligible() && options.current(returnChoice), signal);
  let deferred: { choice: MaterialRequest; message: string } | undefined;

  function publish() {
    if (!deferred || !owns()) return;
    const selection = doc.getSelection();
    if (selection && !selection.isCollapsed) {
      for (let i = 0; i < selection.rangeCount; i++) {
        if (selection.getRangeAt(i).intersectsNode(status)) return;
      }
    }
    const { choice, message } = deferred;
    deferred = undefined;
    if (options.current(choice) && options.eligible()) status.textContent = message;
    else refresh();
  }
  doc.addEventListener('selectionchange', publish, { signal });
  doc.addEventListener('pointerup', publish, { signal });
  doc.addEventListener('pointercancel', publish, { signal });

  function refresh(composing = false) {
    keyboard.reset();
    version++;
    checking = false;
    deferred = undefined;
    status.style.removeProperty('min-block-size');
    const input = options.request();
    const available = !composing && options.eligible() && input.facts.length > 0 && localLetterLanguage(input.language);
    returnChoice = available ? input : undefined;
    if (available) check.removeAttribute('aria-disabled');
    else check.setAttribute('aria-disabled', 'true');
    status.textContent = composing ? '' : !localLetterLanguage(input.language)
      ? 'Use it for Italian or fr-CH for Swiss French.'
      : !input.facts.length ? 'Choose at least one confirmed fact.'
        : !available ? 'Check the selected sources before continuing.' : '';
    check.setAttribute('aria-describedby', status.textContent ? description.id + ' ' + status.id : description.id);
  }
  doc.addEventListener('visibilitychange', () => {
    if (doc.hidden) { held.clear(); refresh(); }
  }, { signal });
  check.onfocus = () => {
    if (doc.getSelection()?.isCollapsed === false) return;
    const hint = check.hasAttribute('aria-disabled') && !checking && status.textContent;
    revealWorkspaceControl(check, hint ? panel : description);
  };

  function revealAnswer(count: number) {
    if (doc.activeElement !== check || !doc.hasFocus() || doc.getSelection()?.isCollapsed === false) return;
    // Measure the closed answers in the status cell at the current width and font.
    // Tabular figures let one sample cover each possible formatted digit count.
    const counts = [9, 99, 999, 9_999, 12_288].map(bytes => countMessage(count, bytes));
    const samples = [...Object.values(guidance), ...counts].map(message => {
      const sample = doc.createElement('p');
      sample.setAttribute('aria-hidden', 'true');
      sample.textContent = message;
      return sample;
    });
    status.style.removeProperty('min-block-size');
    status.after(...samples);
    try {
      // Keep later content stationary even if the reader moves on before the reply.
      const height = status.getBoundingClientRect().height;
      if (height > 0) status.style.minBlockSize = Math.ceil(height) + 'px';
      revealWorkspaceControl(check, status);
    } finally { for (const sample of samples) sample.remove(); }
  }

  // Preserve the keyboard position when a primary press lands on the
  // already focused button. Leave pointer events and click native.
  check.onmousedown = event => {
    if (event.button !== 0 || event.buttons !== 1 || event.detail !== 1 ||
        event.shiftKey || event.ctrlKey || event.altKey || event.metaKey || event.getModifierState('AltGraph') ||
        doc.activeElement !== check || !doc.hasFocus() || doc.hidden || !doc.getSelection()?.isCollapsed ||
        check.closest(':disabled, [aria-disabled="true"], [hidden], [inert], [aria-hidden="true"]')) return;
    if (!checking && owns() && options.eligible() && options.current(options.request())) {
      event.preventDefault();
      keyboard.pressed(event);
    }
  };
  check.onclick = async event => {
    if (!owns() || checking || event.detail > 1 || check.hasAttribute('aria-disabled') || !options.eligible()) return;
    const chosen = options.request();
    if (chosen.kind !== 'letter' || !chosen.facts.length || !localLetterLanguage(chosen.language) ||
        'operationId' in chosen || !options.current(chosen)) return;
    const settle = keyboard.started(event);
    const ticket = ++version;
    checking = true;
    check.setAttribute('aria-disabled', 'true');
    deferred = { choice: chosen, message: pending };
    publish();
    if (ticket !== version || !owns()) return;
    revealAnswer(chosen.facts.length);
    let answer: unknown;
    try {
      answer = await options.read(structuredClone(chosen), structuredClone(options.publication));
    } catch { answer = null; }
    if (!owns() || ticket !== version) return;
    if (!options.current(chosen) || !options.eligible()) { refresh(); return; }
    checking = false;
    check.removeAttribute('aria-disabled');
    const message = explain(answer, chosen);
    deferred = { choice: chosen, message };
    publish();
    if (message === guidance.source_unavailable) keyboard.reset();
    else if (ticket === version && !deferred) settle();
  };
  refresh();
  return { panel, refresh, dispose() {
    lifetime.abort();
    version++;
    returnChoice = undefined;
    deferred = undefined;
    status.textContent = '';
  } };
}
