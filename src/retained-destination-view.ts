import type {
  RetainedDestinationAcknowledgement, RetainedDestinationChecks,
  RetainedDestinationReference, RetainedDestinationStatus,
} from './retained-destination-checks';

type Publish = (text: string) => void;

type Options = {
  api: RetainedDestinationChecks; goalTitle: string; status: HTMLElement; active: () => boolean;
  claimStatus?: () => Publish;
};

const statusText: Record<RetainedDestinationStatus, string> = {
  saved: 'This match is currently saved with this goal.',
  sourceKept: 'This source is still kept for verification.',
  sourceAlreadyKept: 'This choice was refused as a duplicate.',
  sourceRemoved: 'The source was removed.',
  missing: 'No matching saved item was found.',
};
let nextPanel = 0;

export function mountRetainedDestinationChecks(area: HTMLElement, { api, goalTitle, status, active, claimStatus }: Options): { dispose(): void } {
  const doc = area.ownerDocument;
  const elements = new AbortController();
  const panelId = `retained-destination-${++nextPanel}`;
  function button(text: string) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = text;
    control.addEventListener('keydown', event => {
      if ((event.key === 'Enter' || event.key === ' ') && (event.repeat || control.getAttribute('aria-disabled') === 'true'))
        event.preventDefault();
    });
    control.addEventListener('click', event => {
      if (event.detail > 1 || control.getAttribute('aria-disabled') === 'true') {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    });
    return control;
  }
  const expanded = button('Check saved items');
  expanded.setAttribute('aria-expanded', 'false');
  expanded.setAttribute('aria-controls', panelId);
  const panel = doc.createElement('section');
  panel.className = 'retained-search-view';
  panel.id = panelId;
  panel.hidden = true;
  const heading = doc.createElement('h3');
  heading.id = `${panelId}-heading`;
  heading.textContent = `Saved item checks for ${goalTitle}`;
  panel.setAttribute('aria-labelledby', heading.id);
  const explanation = doc.createElement('p');
  explanation.textContent = 'Check references survive when you forget a retained search. Remove a reference to free space. Saved items and search history stay as they are.';
  const rows = doc.createElement('ul');
  const panelResult = doc.createElement('p');
  panelResult.hidden = true;
  panel.append(heading, explanation, panelResult, rows);
  const root = doc.createElement('div');
  root.className = 'retained-choice';
  root.append(expanded, panel);
  area.append(root);

  let generation = 0;
  let attention = 0;
  let busy = false;
  let panelPublish: Publish | undefined;
  let disposed = false;
  let offered: HTMLElement | undefined;
  let acknowledgement: RetainedDestinationAcknowledgement | undefined;
  const checkButtons = new Map<HTMLElement, HTMLButtonElement>();
  const current = (generationAtStart: number) => !disposed && active() && !panel.hidden && generationAtStart === generation;
  const localPublish = (text: string) => { if (!disposed && active()) status.textContent = text; };
  function reportPanel(text: string, publish: Publish, operation?: string) {
    panelResult.hidden = false;
    panelResult.textContent = operation ? `Reference ${operation}: ${text}` : text;
    publish(panelResult.textContent);
  }
  const clearOffer = () => {
    offered?.remove();
    offered = undefined;
    acknowledgement = undefined;
  };

  function withFocus(trigger: HTMLElement, update: () => HTMLElement | undefined, attentionAtStart: number) {
    const owned = doc.activeElement === trigger && attention === attentionAtStart;
    const target = update();
    if (owned && target?.isConnected && active()) target.focus();
  }

  function updateAvailability() {
    const unavailable = busy || acknowledgement !== undefined;
    const checks = new Set(checkButtons.values());
    for (const control of rows.querySelectorAll('button')) {
      const isCheck = checks.has(control);
      const disabled = isCheck ? unavailable : busy;
      // Keep the focused control in place while preventing keyboard and click activation.
      if (disabled) control.setAttribute('aria-disabled', 'true');
      else control.removeAttribute('aria-disabled');
      if (isCheck) control.textContent = disabled ? 'Check unavailable' : 'Check';
    }
  }

  function retire(proposal: RetainedDestinationAcknowledgement) {
    // The adapter only cancels this exact operation and consent if they are still pending on the entry.
    void api.cancel(proposal.operation, proposal.consent).catch(() => {});
  }

  async function work<T>(trigger: HTMLButtonElement, run: (publish: Publish) => Promise<T>,
    update: (result: T, attentionAtStart: number, publish: Publish) => void,
    failed: (attentionAtStart: number, publish: Publish) => void,
    stale?: (result: T) => void) {
    if (busy || !current(generation) || (trigger !== expanded && !panel.contains(trigger))
      || trigger.getAttribute('aria-disabled') === 'true') return;
    const started = ++generation;
    const focus = attention;
    busy = true;
    const publish = claimStatus?.() ?? localPublish;
    panelPublish = publish;
    publish('');
    updateAvailability();
    try {
      const result = await run(publish);
      if (current(started)) update(result, focus, publish);
      else stale?.(result);
    } catch {
      if (current(started)) failed(focus, publish);
    } finally {
      if (current(started)) {
        busy = false;
        updateAvailability();
      }
    }
  }

  function cancelChoice(check: HTMLButtonElement, cancel: HTMLButtonElement, proposal: RetainedDestinationAcknowledgement) {
    void work(cancel, () => api.cancel(proposal.operation, proposal.consent), (_, focus, publish) => {
      withFocus(cancel, () => { clearOffer(); return check; }, focus);
      reportPanel('Removal cancelled.', publish, proposal.operation);
    }, (focus, publish) => {
      withFocus(cancel, () => { clearOffer(); return check; }, focus);
      reportPanel('Removal cancellation is unconfirmed. Check the item again.', publish, proposal.operation);
    });
  }

  function showConfirmation(item: HTMLLIElement, check: HTMLButtonElement, review: HTMLButtonElement,
    proposal: RetainedDestinationAcknowledgement, focus: number) {
    withFocus(review, () => {
      clearOffer();
      acknowledgement = proposal;
      const confirmation = doc.createElement('div');
      confirmation.className = 'actions';
      const text = doc.createElement('p');
      text.textContent = 'Remove this check reference? You will lose this way to check the choice.';
      const cancel = button('Keep check reference');
      const confirm = button('Confirm removal of check reference');
      confirmation.append(text, cancel, confirm);
      offered = confirmation;
      item.append(confirmation);
      cancel.addEventListener('click', () => cancelChoice(check, cancel, proposal));
      confirm.addEventListener('click', () => {
        void work(confirm, () => api.ack(proposal.operation, proposal.consent), (_, previousFocus, publish) => {
          withFocus(confirm, () => {
            const next = item.nextElementSibling;
            const prior = item.previousElementSibling;
            clearOffer();
            checkButtons.delete(item);
            item.remove();
            return (next && checkButtons.get(next as HTMLElement)) || (prior && checkButtons.get(prior as HTMLElement)) || expanded;
          }, previousFocus);
          reportPanel('Check reference removed.', publish);
        }, (previousFocus, publish) => {
          withFocus(confirm, () => { clearOffer(); return check; }, previousFocus);
          reportPanel('Removal is unconfirmed. Reopen saved item checks to see the current references.', publish, proposal.operation);
        });
      });
      return cancel;
    }, focus);
  }

  function row(reference: RetainedDestinationReference) {
    const item = doc.createElement('li');
    const kind = reference.kind === 'saveMatch' ? 'Saved match' : 'Source to verify';
    const title = doc.createElement('h4');
    title.textContent = kind;
    const identity = doc.createElement('p');
    identity.className = 'retained-observation';
    identity.textContent = `Reference ${reference.operation}`;
    const check = button('Check');
    check.setAttribute('aria-label', `Check ${kind.toLowerCase()} reference ${reference.operation}`);
    const checked = doc.createElement('p');
    checked.hidden = true;
    const reportCheck = (text: string, publish: Publish) => {
      checked.hidden = false;
      checked.textContent = 'Last check · ' + text;
      publish(`Reference ${reference.operation}: ${text}`);
    };
    checkButtons.set(item, check);
    check.addEventListener('click', () => {
      if (busy || !current(generation) || acknowledgement) return;
      clearOffer();
      void work(check, () => api.check(reference.operation), (result, _, publish) => {
        reportCheck(statusText[result], publish);
        const review = button('Remove check reference');
        offered = review;
        item.append(review);
        review.addEventListener('click', () => {
          void work(review, publish => {
            publish('Preparing the check reference review…');
            return api.review(reference.operation);
          }, (proposal, focus, publish) => {
            showConfirmation(item, check, review, proposal, focus);
            publish('Review the check reference before removing it.');
          }, (focus, publish) => {
              withFocus(review, () => { clearOffer(); return check; }, focus);
              reportPanel('Removal review is unavailable. Check the item again.', publish, reference.operation);
            }, retire);
        });
      }, (_, publish) => reportCheck('Saved item check unavailable.', publish));
    });
    item.append(title, identity, check, checked);
    return item;
  }

  expanded.addEventListener('click', () => {
    if (disposed || !active()) return;
    if (!panel.hidden) {
      const retiring = !busy ? acknowledgement : undefined;
      ++generation;
      busy = false;
      panelPublish?.('');
      panelPublish = undefined;
      panel.hidden = true;
      expanded.setAttribute('aria-expanded', 'false');
      clearOffer();
      rows.replaceChildren();
      checkButtons.clear();
      if (retiring) retire(retiring);
      return;
    }
    panel.hidden = false;
    expanded.setAttribute('aria-expanded', 'true');
    panelResult.hidden = true;
    void work(expanded, publish => {
      publish('Checking saved item references…');
      return api.list();
    }, (records, _, publish) => {
      for (const record of records) rows.append(row(record));
      reportPanel(records.length ? 'Choose a reference to check.' : 'No saved item check references for this goal.', publish);
    }, (_, publish) => reportPanel('Saved item check references are unavailable.', publish));
  }, { signal: elements.signal });

  for (const event of ['focusin', 'pointerdown', 'keydown', 'selectionchange', 'scroll']) {
    doc.addEventListener(event, () => { ++attention; }, { capture: true, signal: elements.signal });
  }
  return {
    dispose() {
      if (disposed) return;
      disposed = true;
      ++generation;
      elements.abort();
      const retiring = acknowledgement;
      clearOffer();
      if (retiring && !busy) retire(retiring);
      root.remove();
    },
  };
}
