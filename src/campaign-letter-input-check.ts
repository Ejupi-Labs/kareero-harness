import './campaign-letter-input-check.css';
import type { MaterialRequest } from './campaign-reviewed-material';
import type { PacketPublication } from './campaign-packet-row';
import { localLetterLanguage } from './campaign-local-letter';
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
  const total = selectedBytes.toLocaleString('en-US');
  return factCount + (factCount === 1 ? ' confirmed fact' : ' confirmed facts') +
    ' · ' + total + ' of 12,288 bytes. The selected text fits. The model, complete request and token limit still need checking.';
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
  function refresh(composing = false) {
    version++;
    checking = false;
    const input = options.request();
    const available = !composing && options.eligible() && input.facts.length > 0 && localLetterLanguage(input.language);
    if (available) check.removeAttribute('aria-disabled');
    else check.setAttribute('aria-disabled', 'true');
    status.textContent = composing ? '' : !localLetterLanguage(input.language)
      ? 'For a local model draft, choose it for Italian or fr-CH for Swiss French.'
      : !input.facts.length ? 'Choose at least one confirmed fact.'
        : !available ? 'Check the selected sources before continuing.' : '';
  }
  doc.addEventListener('visibilitychange', () => {
    if (doc.hidden) { held.clear(); refresh(); }
  }, { signal });
  check.onfocus = () => revealWorkspaceControl(check, description);
  check.onclick = async event => {
    const owns = () => !signal.aborted && panel.isConnected && panel.contains(check) && panel.contains(status)
      && !panel.closest('[hidden], [inert], [aria-hidden="true"]');
    if (!owns() || checking || event.detail > 1 || check.hasAttribute('aria-disabled') || !options.eligible()) return;
    const chosen = options.request();
    if (chosen.kind !== 'letter' || !chosen.facts.length || !localLetterLanguage(chosen.language) ||
        'operationId' in chosen || !options.current(chosen)) return;
    const ticket = ++version;
    checking = true;
    check.setAttribute('aria-disabled', 'true');
    status.textContent = 'Checking the selected sources on this device…';
    let answer: unknown;
    try {
      answer = await options.read(structuredClone(chosen), structuredClone(options.publication));
    } catch { answer = null; }
    if (!owns() || ticket !== version) return;
    if (!options.current(chosen) || !options.eligible()) { refresh(); return; }
    checking = false;
    check.removeAttribute('aria-disabled');
    status.textContent = explain(answer, chosen);
  };
  refresh();
  return { panel, refresh, dispose() { lifetime.abort(); version++; status.textContent = ''; } };
}
