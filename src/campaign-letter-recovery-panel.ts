import { letterSlots, type LetterDraftInput, type LetterDraftOutcome, type LetterSlot } from './campaign-letter-draft';
import { laterVersionWords } from './document-lines';
import type { LetterRecovery } from './campaign-letter-recovery';

export function letterRecoveryPanel(doc: Document, service: LetterRecovery,
  onRecorded?: (input: LetterDraftInput, outcome: LetterDraftOutcome) => void,
  /** When given, a panel which is only out of the page still takes its answer until this aborts. */
  closed?: AbortSignal) {
  const panel = doc.createElement('section'), rows = doc.createElement('ul'), detail = doc.createElement('section');
  const historyHeading = doc.createElement('h2');
  historyHeading.textContent = 'Draft save history';
  historyHeading.tabIndex = -1;
  const message = doc.createElement('p');
  message.setAttribute('role', 'status');
  const button = (label: string, run: () => void) => {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    control.onclick = run;
    return control;
  };
  let before: string | null = null, pageBusy = false, generation = 0;
  let shownRequest: string | undefined;
  let submittedLink: HTMLButtonElement | undefined;
  const seen = new Set<string>();
  const open = button('View draft save history', () => { void page(false); });
  const more = button('Earlier draft saves', () => { void page(true); });
  more.hidden = true;
  panel.append(historyHeading, open, rows, more, message, detail);

  async function page(earlier: boolean) {
    if (pageBusy || earlier && !before) return;
    pageBusy = true;
    const reply = await service.history(earlier ? before : null);
    pageBusy = false;
    if (!panel.isConnected) return;
    if (reply === 'later_version') {
      message.textContent = laterVersionWords;
      return;
    }
    if (!reply || earlier && reply.saves.some(row => seen.has(row.input.requestId))) {
      message.textContent = 'Draft save history could not be confirmed. You can check again.';
      return;
    }
    if (!earlier) { rows.replaceChildren(); seen.clear(); }
    const focusFirst = doc.activeElement === (earlier ? more : open);
    let first: HTMLButtonElement | undefined;
    for (const { input, outcome } of reply.saves) {
      seen.add(input.requestId);
      const li = doc.createElement('li');
      const parent = input.expectedParent ? 'expected parent ' + input.expectedParent : 'before the first authored revision';
      const row = button('Draft save · ' + outcome.status + ' · ' + parent + ' · request ' + input.requestId, () => {
        show(input, row);
      });
      first ??= row;
      li.append(row); rows.append(li);
    }
    before = reply.nextBefore;
    more.hidden = before === null;
    message.textContent = seen.size ? '' : 'No draft saves were recorded for this cover letter.';
    if (focusFirst) (first ?? open).focus();
  }

  function show(input: LetterDraftInput, invoker?: HTMLButtonElement) {
    const version = ++generation;
    shownRequest = input.requestId;
    const heading = doc.createElement('h3');
    heading.textContent = 'Draft save request';
    const identity = doc.createElement('p');
    identity.textContent = 'Request ' + input.requestId + ' · ' + (input.expectedParent ? 'Expected parent ' + input.expectedParent : 'Before the first authored revision');
    const words = doc.createElement('dl');
    for (const slot of Object.keys(letterSlots) as LetterSlot[]) {
      const term = doc.createElement('dt'), value = doc.createElement('dd');
      term.textContent = letterSlots[slot];
      value.className = 'profile-text';
      value.textContent = input.wording[slot] || 'Empty';
      words.append(term, value);
    }
    let busy = false, allowed = false;
    const status = doc.createElement('p');
    status.setAttribute('role', 'status');
    const check = button('Check this draft save', () => { void resolve(false); });
    const resume = button('Continue this draft save', () => { void resolve(true); });
    resume.hidden = true;
    const back = button('Back to draft save history', () => {
      ++generation;
      shownRequest = undefined;
      detail.replaceChildren();
      (invoker?.isConnected ? invoker : historyHeading).focus();
    });
    detail.replaceChildren(heading, identity, words, check, resume, status, back);
    if (invoker) check.focus();

    async function resolve(continuing: boolean) {
      if (busy || continuing && !allowed) return;
      busy = true;
      allowed = false;
      const owner = continuing ? resume : check;
      owner.setAttribute('aria-busy', 'true');
      resume.setAttribute('aria-disabled', 'true');
      status.textContent = continuing ? 'Continuing this draft save…' : 'Checking this draft save…';
      const result = await (continuing ? service.continue(input) : service.check(input)).catch(() => ({ status: 'unavailable' as const }));
      if ((closed ? closed.aborted : !panel.isConnected) || version !== generation) return;
      busy = false;
      owner.removeAttribute('aria-busy');
      allowed = result.status === 'recorded' && result.canContinue && !continuing;
      if (!allowed && doc.activeElement === resume) check.focus({ preventScroll: true });
      resume.hidden = !allowed;
      resume.removeAttribute('aria-disabled');
      if (result.status === 'later_version') status.textContent = laterVersionWords;
      else if (result.status === 'unavailable') status.textContent = 'This request could not be confirmed. Check this draft save again.';
      else if (result.status === 'unobserved') status.textContent = 'No draft save was observed for this exact request.';
      else if (result.status === 'recorded') {
        const outcome = result.outcome;
        switch (outcome.status) {
          case 'pending': status.textContent = allowed ? 'This draft save is pending. You can continue it.' :
            'This draft save is held. Its expected parent or current source could not be confirmed. Your wording is retained.'; break;
          case 'saved': status.textContent = 'Draft saved. Authored revision ' + outcome.revision.ordinal + ' · ' + outcome.revision.id; break;
          case 'conflict': status.textContent = 'Another draft was saved first. Your wording is retained. Current revision ' + outcome.current.id; break;
          case 'retired': status.textContent = 'No changed draft was saved. Your wording is retained.'; break;
        }
        onRecorded?.(input, outcome);
      }
    }
  }
  function submitted(input: LetterDraftInput) {
    if (!shownRequest) { show(input); return; }
    if (shownRequest === input.requestId) return;
    if (submittedLink) submittedLink.remove();
    const link = button('Open your submitted draft save', () => show(input, link));
    submittedLink = link;
    panel.insertBefore(link, detail);
  }
  return { panel, submitted };
}
