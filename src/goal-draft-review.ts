import type { DraftAdapter, DraftReceipt } from './local-goal-drafts';
import { isGoalId, validateDraft } from './local-goals';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import { holdTypedForm } from './unsaved-wording-departure';

export function mountGoalDraftReview(
  root: HTMLElement,
  adapter: DraftAdapter,
  back: () => void,
  openGoal: (id: string) => void,
  remembered: { requestId: string | null },
  workspace?: Pick<CvDraftWorkspace, 'holdLeave'>,
) {
  const doc = root.ownerDocument;
  let active = true;
  let busy = false;
  let record: DraftReceipt | null = null;
  let uncertain = false;
  // My title and aim for each request, over the proposed ones.
  const edits = new Map<string, { title: string; aim: string; changed: boolean }>();
  // The request whose decision is on its way to storage. Its words are no longer at stake.
  let sending: string | null = null;
  const atStake = () => [...edits].filter(([id]) => id !== sending);
  const heading = doc.createElement('h1');
  heading.textContent = 'Review goal draft';
  heading.tabIndex = -1;
  const status = doc.createElement('p');
  status.setAttribute('role', 'status');
  const body = doc.createElement('div');
  body.className = 'editor';
  status.className = 'intro';
  status.id = 'goal-draft-status';
  // The app's own route to Today asks, as it does for the navigation.
  const backButton = control('Back to Today', back);
  root.replaceChildren(heading, status, body, backButton);
  const unsaved = holdTypedForm({
    host: root, panel: body, identity: 'goal-draft', workspace,
    unsaved: () => atStake().some(([, edit]) => edit.changed),
    typed: atStake,
    fallback: () => body.querySelector<HTMLElement>('[data-return-to-edits]:not(:disabled)') ??
      body.querySelector<HTMLElement>('textarea:not(:disabled), button:not(:disabled)') ?? heading,
  });
  heading.focus();

  function control(label: string, action: () => void, primary = false) {
    const button = doc.createElement('button');
    button.type = 'button';
    button.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
    button.textContent = label;
    button.addEventListener('click', action);
    return button;
  }
  function text(label: string, value: string) {
    const row = doc.createElement('p');
    const strong = doc.createElement('strong');
    strong.textContent = label + ' ';
    row.append(strong, doc.createTextNode(value));
    return row;
  }
  function lock(value: boolean) {
    busy = value;
    body.setAttribute('aria-busy', String(value));
    for (const item of body.querySelectorAll<HTMLInputElement | HTMLButtonElement | HTMLTextAreaElement>(
      'input,button,textarea',
    ))
      item.disabled = value;
  }
  function lookup() {
    const details = doc.createElement('details');
    const summary = doc.createElement('summary');
    summary.textContent = 'Check a request by ID';
    const label = doc.createElement('label');
    label.textContent = 'Request ID';
    const field = doc.createElement('input');
    field.autocomplete = 'off';
    field.spellcheck = false;
    label.append(field);
    const button = control('Check request', () => {
      if (!isGoalId(field.value)) {
        status.textContent = 'Enter the request ID from the CLI receipt.';
        field.focus();
        return;
      }
      remembered.requestId = field.value;
      void load();
    });
    details.append(summary, label, button);
    return details;
  }
  /** The way back to words typed for a request which is not the one shown. */
  function returns(shownId: string | null | undefined) {
    const waiting = [...edits].filter(([id, edit]) => edit.changed && id !== shownId);
    return waiting.map(([id]) => {
      const button = control('Return to your edited request' + (waiting.length > 1 ? ' ' + id : ''), () => {
        remembered.requestId = id;
        void load();
      });
      button.dataset.returnToEdits = '';
      return button;
    });
  }
  function show(row: DraftReceipt | null, message: string) {
    record = row;
    uncertain = false;
    body.replaceChildren();
    status.textContent = message;
    if (row && row.status !== 'pending') edits.delete(row.requestId);
    if (!row) {
      body.append(
        control('Check for a draft', () => {
          remembered.requestId = null;
          void load();
        }),
        lookup(),
        ...returns(null),
      );
      return;
    }
    body.append(text('Request ID', row.requestId), text('Goal ID', row.goalId));
    if (row.status !== 'pending') {
      const aim = text('Aim', row.aim ?? 'No aim provided.');
      aim.className = 'goal-aim';
      body.append(text('Title', row.title), aim);
      if (row.status === 'confirmed')
        body.append(control('Open saved goal', () => unsaved.requestLeave(() => openGoal(row.goalId)), true));
      body.append(
        control('Check for another draft', () => {
          remembered.requestId = null;
          void load();
        }),
        lookup(),
        ...returns(row.requestId),
      );
      return;
    }
    const form = doc.createElement('form');
    form.noValidate = true;
    const titleLabel = doc.createElement('label');
    titleLabel.className = 'field';
    titleLabel.textContent = 'Goal title';
    const title = doc.createElement('input');
    title.value = edits.get(row.requestId)?.title ?? row.title;
    title.required = true;
    titleLabel.append(title);
    const aimLabel = doc.createElement('label');
    aimLabel.className = 'field';
    aimLabel.textContent = 'Aim (optional)';
    const aim = doc.createElement('textarea');
    aim.value = edits.get(row.requestId)?.aim ?? row.aim ?? '';
    aimLabel.append(aim);
    const confirm = doc.createElement('button');
    confirm.type = 'submit';
    confirm.className = 'button button-primary';
    confirm.textContent = 'Confirm and save goal';
    const decline = control('Decline draft', () => void resolve('decline'));
    for (const field of [title, aim]) {
      field.addEventListener('input', () => {
        field.removeAttribute('aria-invalid');
        edits.set(row.requestId, { title: title.value, aim: aim.value,
          changed: title.value !== row.title || aim.value !== (row.aim ?? '') });
      });
    }
    const actions = doc.createElement('div');
    actions.className = 'form-actions actions';
    actions.append(confirm, decline);
    form.append(titleLabel, aimLabel, actions);
    body.append(form, lookup(), ...returns(row.requestId));
    form.addEventListener('submit', (e) => {
      e.preventDefault();
      void resolve('confirm');
    });
    async function resolve(action: 'confirm' | 'decline') {
      if (busy || uncertain || !active) return;
      const selection = { requestId: row!.requestId, goalId: row!.goalId };
      const checked = validateDraft(title.value, aim.value);
      if (action === 'confirm' && !checked.ok) {
        status.textContent = checked.message;
        const error = checked.field === 'title' ? title : aim;
        error.setAttribute('aria-invalid', 'true');
        error.setAttribute('aria-describedby', status.id);
        error.focus();
        return;
      }
      remembered.requestId = selection.requestId;
      lock(true);
      sending = selection.requestId;
      status.textContent = action === 'decline' ? 'Declining draft…' : 'Saving goal…';
      try {
        const result =
          action === 'confirm' && checked.ok
            ? await adapter.confirm({ ...selection, title: checked.title, aim: checked.aim })
            : await adapter.decline(selection);
        if (!active) return;
        edits.delete(selection.requestId);
        show(result, result.status === 'confirmed' ? 'Goal saved.' : 'Draft declined.');
        // An open question about another request keeps the focus it took.
        if (!unsaved.asking()) focusFirst();
      } catch {
        if (!active) return;
        uncertain = true;
        const check = control('Check this request', () => void load());
        body.replaceChildren(text('Request ID', selection.requestId), check);
        status.textContent = 'The outcome could not be confirmed. Check this request before deciding again.';
        if (!unsaved.asking()) check.focus();
      } finally {
        sending = null;
        if (active) lock(false);
      }
    }
  }
  function focusFirst() {
    (body.querySelector<HTMLElement>('button,input,summary') ?? heading).focus();
  }
  async function load() {
    if (busy || !active) return;
    const requestId = remembered.requestId;
    lock(true);
    status.textContent = 'Checking local drafts…';
    try {
      const row = requestId ? await adapter.check(requestId) : await adapter.pending();
      if (!active) return;
      if (
        requestId &&
        (!row ||
          row.requestId !== requestId ||
          (record && record.requestId === requestId && record.goalId !== row.goalId))
      ) {
        throw new Error('unavailable');
      }
      if (row) remembered.requestId = row.requestId;
      show(
        row,
        row?.status === 'pending'
          ? 'Review these details before saving a goal.'
          : row?.status === 'confirmed'
            ? 'This request created the saved goal shown below.'
            : row?.status === 'declined'
              ? 'This draft was declined.'
              : 'No CLI goal draft is waiting.',
      );
      if (doc.activeElement === doc.body || doc.activeElement === heading) focusFirst();
    } catch {
      if (!active) return;
      const retry = control('Try checking again', () => void load());
      body.replaceChildren(retry, lookup(), ...returns(requestId));
      status.textContent = 'Couldn’t check the requested local draft.';
      if (doc.activeElement === doc.body || doc.activeElement === heading) retry.focus();
    } finally {
      if (active) lock(false);
    }
  }
  void load();
  return {
    dispose() {
      active = false;
      unsaved.dispose();
    },
  };
}
