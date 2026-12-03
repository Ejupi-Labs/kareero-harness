import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';

type Selection = { attemptId: string; previewId: string };
type Action = 'check' | 'setUp' | 'use';
type State = 'unregistered' | 'enrolled' | 'humanStepRequired' | 'ready';

const descriptions: Record<State, string> = {
  unregistered: 'Create a credential for this attempt in your operating system’s protected store.',
  enrolled: 'Use the saved credential to verify this attempt with the controlled portal.',
  humanStepRequired: 'The credential was verified. Complete the human confirmation at the controlled portal, then check this attempt.',
  ready: 'The portal checks are complete. Return to the application review to choose whether to submit.',
};

function message(error: unknown) {
  switch (error) {
    case 'platformUnavailable': return 'This platform does not yet support the controlled portal credential store.';
    case 'vaultUnavailable': return 'The credential store is unavailable. Unlock it, then check this attempt.';
    case 'credentialMissing': return 'The credential for this attempt is missing from this device. Restore access to the original credential before continuing.';
    case 'credentialMismatch':
    case 'approvalMismatch': return 'This checkpoint no longer matches the approved attempt. Return to the application review.';
    default: return 'Kareero could not confirm the portal checkpoint. Check this attempt again.';
  }
}

/** Mount inside the enclosing approved application view; dispose before switching attempts. */
export function mountPortalCheckpoint(
  root: HTMLElement,
  selection: Selection,
  call: Invoke = invoke,
  onReadiness?: (ready: boolean) => void,
) {
  const { attemptId, previewId } = selection;
  const doc = root.ownerDocument;
  const heading = doc.createElement('h2');
  heading.textContent = 'Controlled test portal';
  const explanation = doc.createElement('p');
  explanation.textContent = 'The portal requests one generated credential for this approved application.';
  const status = doc.createElement('p');
  status.setAttribute('role', 'status');
  const actions = doc.createElement('div');
  actions.className = 'form-actions actions';
  root.replaceChildren(heading, explanation, status, actions);
  let active = true;
  let busy = false;

  function button(label: string, action: Action) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    control.addEventListener('click', () => void run(action));
    actions.append(control);
  }

  async function run(action: Action) {
    if (!active || busy) return;
    const restoreFocus = actions.contains(doc.activeElement);
    busy = true;
    onReadiness?.(false);
    actions.setAttribute('aria-busy', 'true');
    for (const control of actions.querySelectorAll('button')) control.disabled = true;
    try {
      const result = await waitForNativeResponse(call('review_portal_checkpoint', {
        input: { attemptId, previewId, action },
      }), 10_000);
      if (!active) return;
      if (!result || typeof result !== 'object') throw new Error();
      const view = result as Record<string, unknown>;
      if (view.attemptId !== attemptId || view.previewId !== previewId ||
          typeof view.state !== 'string' || !Object.hasOwn(descriptions, view.state)) throw new Error();
      const state = view.state as State;
      onReadiness?.(state === 'ready');
      actions.replaceChildren();
      status.textContent = descriptions[state];
      if (state === 'unregistered') button('Create the portal credential', 'setUp');
      if (state === 'enrolled') button('Use the portal credential', 'use');
      if (state !== 'ready') button('Check this attempt', 'check');
    } catch (error) {
      if (!active) return;
      status.textContent = message(error);
      actions.replaceChildren();
      button('Check this attempt', 'check');
    } finally {
      busy = false;
      if (active) {
        actions.removeAttribute('aria-busy');
        if (restoreFocus) {
          const next = actions.querySelector('button') ?? status;
          if (next === status) status.tabIndex = -1;
          next.focus();
        }
      }
    }
  }

  if (isGoalId(attemptId) && isGoalId(previewId)) {
    status.textContent = 'Checking this attempt…';
    void run('check');
  } else {
    status.textContent = 'This approved attempt could not be identified.';
  }
  return () => { active = false; };
}
