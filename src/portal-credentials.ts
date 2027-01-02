import './portal-credentials.css';
import {
  createNativePortalCredentialService, decisions, portalActions, portalPolicy,
  type Decision, type PortalCredential, type PortalCredentialService, type PortalIdentity,
  type PortalInventory, type PortalPolicy, type PreparationReview,
} from './portal-credentials-native';

const decisionLabel: Record<Decision, string> = {
  manual: 'Manual',
  review: 'Ask first',
  delegable: 'Allow within a mandate',
};
const statusLabel: Record<PortalCredential['localStatus'], string> = {
  unchecked: 'Local password not checked',
  present: 'Password available on this device',
  missing: 'Local password missing',
  unavailable: 'System credential store unavailable',
  cleanup_pending: 'Local cleanup needs a check',
};
const registrationLabel: Record<PortalCredential['registrationStatus'], string> = {
  none: '',
  proposed: 'Registration prepared',
  pending: 'Registration pending',
  confirmed: 'Registration confirmed',
  uncertain: 'Registration outcome uncertain',
};
const errors: Record<string, string> = {
  invalid_input: 'Check the HTTPS origin, tenant and account, or enter a supported password.',
  conflict: 'That account already exists or this action has already been used. Refresh to check the list.',
  stale_revision: 'This account changed. Refresh and review it again.',
  cancelled: 'Password entry cancelled.',
  unsupported: 'This action is unavailable on this device.',
  unavailable: 'The local portal password manager is unavailable. Try checking again.',
  not_found: 'This entry is no longer available. Refresh to check the list.',
  authority_required: 'Review the exact account in the active Kareero window before continuing.',
  authority_expired: 'The registration review expired. Start a new review.',
  uncertain: 'The change could not be confirmed. Refresh and check the affected entry before trying again.',
};
const escape = (text: string) => text.replace(/[&<>"']/g, char => ({
  '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
}[char]!));
const policyMode = (policy: PortalPolicy) =>
  decisions.find(choice => Object.values(policy).every(value => value === choice)) ?? 'custom';
const safeError = (reason: unknown) =>
  typeof reason === 'string' && Object.hasOwn(errors, reason) ? errors[reason] : errors.unavailable;

type Editor =
  | { kind: 'add' | 'prepare'; identity: PortalIdentity; decision: Decision }
  | { kind: 'policy'; row: PortalCredential; policy: PortalPolicy; advanced: boolean }
  | { kind: 'remove'; row: PortalCredential }
  | { kind: 'review'; receipt: PreparationReview };

export function createPortalCredentialSettings(options: {
  onBack: () => void;
  announce?: (message: string) => void;
  service?: PortalCredentialService;
  makeId?: () => string;
}) {
  const service = options.service ?? createNativePortalCredentialService();
  const makeId = options.makeId ?? (() => crypto.randomUUID());
  let host: HTMLElement | null = null;
  let generation = 0;
  let inventory: PortalInventory | null = null;
  let busy = false;
  let feedback = '';
  let editor: Editor | null = null;
  let search = '';
  let searchDraft = '';
  let cursor: string | null = null;
  let previous: (string | null)[] = [];
  // Whether the last reading of the list failed.
  let unread = false;

  function button(label: string, action: string, id = '', secondary = false, disabled = busy) {
    return '<button type="button" class="button ' + (secondary ? 'button-secondary' : 'button-primary')
      + '" data-portal-action="' + action + '" data-ref="' + escape(id)
      + '" data-portal-focus="' + action + (id ? '-' + escape(id) : '') + '"'
      + (disabled ? ' disabled' : '') + '>' + label + '</button>';
  }

  function identify(identity: PortalIdentity) {
    return '<span class="portal-origin" dir="ltr">' + escape(identity.origin) + '</span>'
      + '<span>' + (identity.realm.kind === 'tenant'
        ? 'Tenant <bdi>' + escape(identity.realm.key) + '</bdi> · ' : '')
      + 'Account <bdi>' + escape(identity.account) + '</bdi></span>';
  }

  function choices(selection: Decision | 'custom', withCustom = false) {
    return (withCustom ? '<option value="custom" disabled selected>Custom choices</option>' : '')
      + decisions.map(choice => '<option value="' + choice + '"' + (selection === choice ? ' selected' : '')
        + '>' + decisionLabel[choice] + '</option>').join('');
  }

  function renderEditor() {
    if (!editor) return '';
    const cancel = button('Cancel', 'cancel', '', true);
    const dialog = (heading: string, content: string, controls: string) =>
      '<section class="portal-editor" aria-labelledby="portal-editor-heading">'
      + '<h2 id="portal-editor-heading" tabindex="-1" data-portal-focus="editor">' + heading + '</h2>'
      + content + '<div class="actions form-actions">' + controls + cancel + '</div></section>';
    if (editor.kind === 'remove') {
      return dialog('Remove this sign-in?', '<p class="portal-identity">' + identify(editor.row.identity)
        + '</p><p>Kareero will delete the saved password from this device and disable its use here.</p>',
      button('Remove sign-in', 'confirm-remove'));
    }
    if (editor.kind === 'review') {
      return dialog('Prepare this registration?', '<p class="portal-identity">' + identify(editor.receipt.identity)
        + '</p><p>Kareero will generate and save one password on this device. The portal will be contacted only after a separate approval or an eligible mandate.</p>',
      button('Generate and save', 'confirm-stage'));
    }
    if (editor.kind === 'policy') {
      const mode = policyMode(editor.policy);
      const advanced = editor.advanced ? ' open' : '';
      return dialog('Agent access', '<p class="portal-identity">' + identify(editor.row.identity) + '</p>'
        + '<p>Choose when Kareero can use this account in an approved portal workflow.</p>'
        + '<label class="field">Agent access<select data-portal-policy="preset"' + (busy ? ' disabled' : '') + '>'
        + choices(mode, mode === 'custom') + '</select></label>'
        + '<details data-portal-advanced' + advanced + '><summary>Set permissions by action</summary>'
        + '<div class="portal-policy-actions">' + Object.entries(portalActions).map(([action, label]) =>
          '<label class="field">' + label + '<select data-portal-policy="' + action + '"'
          + (busy ? ' disabled' : '') + '>' + choices(editor?.kind === 'policy'
            ? editor.policy[action as keyof PortalPolicy] : 'manual') + '</select></label>'
        ).join('') + '</div></details>', button('Save agent access', 'save-policy'));
    }
    const identity = editor.identity;
    const preparing = editor.kind === 'prepare';
    const tenant = identity.realm.kind === 'tenant';
    const tenantKey = identity.realm.kind === 'tenant' ? identity.realm.key : '';
    return '<form class="portal-editor" data-portal-form aria-labelledby="portal-editor-heading">'
      + '<h2 id="portal-editor-heading" tabindex="-1" data-portal-focus="editor">'
      + (preparing ? 'Prepare a registration' : 'Add a sign-in') + '</h2>'
      + '<fieldset' + (busy ? ' disabled' : '') + '>'
      + '<label class="field">Portal origin<input name="origin" type="text" inputmode="url" required maxlength="1024"'
      + ' placeholder="https://careers.example" value="' + escape(identity.origin) + '"></label>'
      + '<label class="portal-check"><input name="tenantMode" type="checkbox"' + (tenant ? ' checked' : '')
      + '> This portal has separate tenants</label>'
      + '<label class="field" data-portal-tenant' + (tenant ? '' : ' hidden') + '>Tenant<input name="tenant" type="text" maxlength="128"'
      + (tenant ? ' required' : '') + ' value="' + escape(tenantKey) + '"></label>'
      + '<label class="field">Account<input name="account" type="text" maxlength="256" required value="'
      + escape(identity.account) + '"></label>'
      + (preparing
        ? '<label class="field">Agent access<select name="mode"><option value="review"'
          + (editor.decision === 'review' ? ' selected' : '') + '>Ask first</option>'
          + '<option value="delegable"' + (editor.decision === 'delegable' ? ' selected' : '')
          + '>Allow within a mandate</option></select></label>'
        : '')
      + '</fieldset><div class="actions form-actions"><button type="submit" class="button button-primary"'
      + (busy ? ' disabled' : '') + '>' + (preparing ? 'Review preparation' : 'Enter password')
      + '</button>' + cancel + '</div></form>';
  }

  function renderRow(row: PortalCredential) {
    const id = row.credentialRef;
    const mode = policyMode(row.policy);
    const pending = row.writePending || row.localStatus === 'cleanup_pending';
    return '<li class="portal-row"><div class="portal-identity">' + identify(row.identity) + '</div>'
      + '<p class="supporting">' + (row.writePending ? 'Save needs a check' : statusLabel[row.localStatus])
      + (row.enabled ? '' : ' · Disabled') + (row.registrationStatus === 'none' ? ''
        : ' · ' + registrationLabel[row.registrationStatus]) + '</p>'
      + '<p class="supporting">Agent access: ' + (mode === 'custom' ? 'Custom choices' : decisionLabel[mode]) + '</p>'
      + '<div class="actions portal-row-actions">' + button('Check status', 'check', id, true)
      + (pending || inventory?.nativeEntry !== true ? '' : button('Replace password', 'replace', id, true,
        busy || (row.registrationStatus !== 'none' && row.registrationStatus !== 'confirmed'))
        + button(row.enabled ? 'Disable' : 'Enable', 'enable', id, true)
        + button('Agent access', 'policy', id, true)
        + button('Remove', 'remove', id, true)) + '</div></li>';
  }

  function focus(key: string) {
    if (!host) return;
    const element = Array.from(host.querySelectorAll<HTMLElement>('[data-portal-focus]'))
      .find(node => node.dataset.portalFocus === key);
    element?.focus();
  }

  function emptyInventoryMessage() {
    if (cursor !== null) return 'No accounts remain on this page. Go to the previous page or refresh.';
    return search ? 'No accounts match your search.' : 'No portal sign-ins have been saved.';
  }

  function render(focusKey?: string) {
    if (!host) return;
    const status = busy ? 'Working…' : feedback;
    const emptyMessage = inventory && !inventory.entries.length ? emptyInventoryMessage() : '';
    host.innerHTML = '<section class="portal-settings" aria-labelledby="portal-credentials-heading">'
      + '<h1 id="portal-credentials-heading" tabindex="-1" data-portal-focus="heading">Portal passwords</h1>'
      + '<div class="actions form-actions">' + button('Back to Settings', 'back', '', true, false)
      + (inventory?.nativeEntry ? button('Add sign-in', 'add') : '')
      + (inventory?.localPreparation ? button('Prepare a registration', 'prepare', '', true) : '')
      + button('Refresh', 'refresh', '', true) + '</div>'
      + '<p class="portal-feedback" role="status" tabindex="-1" data-portal-focus="feedback">'
      + escape(status) + '</p>'
      + (editor ? renderEditor() : '')
      + (inventory ? (!inventory.nativeEntry
        ? inventory.terminalEntry
          ? '<p class="supporting">Manage local sign-ins in Terminal with <code>kareero-cli portal-passwords</code> followed by <code>add</code>, <code>replace</code>, <code>check</code>, <code>disable</code>, <code>enable</code> or <code>remove</code>.</p>'
          : '<p class="supporting">Secure password entry is unavailable on this device.</p>' : '')
        + '<form class="portal-search" data-portal-search><label class="field">Search portal accounts'
        + '<input type="search" name="portalSearch" data-portal-focus="search" maxlength="128" value="'
        + escape(searchDraft) + '"' + (busy ? ' disabled' : '') + '></label>'
        + '<button type="submit" class="button button-secondary"' + (busy ? ' disabled' : '') + '>Search</button></form>'
        + (previous.length || inventory.nextCursor
          ? '<nav class="actions portal-pagination" aria-label="Portal account pages">'
            + button('Previous page', 'previous', '', true, busy || !previous.length)
            + button('Next page', 'next', '', true, busy || !inventory.nextCursor)
            + '</nav>' : '')
        + (inventory.entries.length ? '<ul class="portal-rows">' + inventory.entries.map(renderRow).join('') + '</ul>' : '')
        + (emptyMessage && emptyMessage !== status ? '<p class="supporting">' + escape(emptyMessage) + '</p>' : '') : '')
      + '</section>';
    if (focusKey) focus(focusKey);
  }

  function update(rowId: string, row: PortalCredential | null) {
    if (!inventory) return;
    const entries = inventory.entries.flatMap(item => item.credentialRef !== rowId ? [item] : row ? [row] : []);
    inventory = { ...inventory, entries };
  }

  async function createThenRefresh(action: () => Promise<PortalCredential>) {
    const request = { search, cursor };
    const saved = await action();
    const page = await service.list(request).catch(() => null);
    return { saved, page };
  }

  async function run<T>(
    work: () => Promise<T>,
    success: (value: T) => string,
    focusAfter = 'feedback',
    failed = safeError,
  ) {
    if (busy || !host) return;
    const owner = generation;
    busy = true;
    render();
    let message: string;
    try {
      const value = await work();
      if (owner !== generation) return;
      message = success(value);
    } catch (reason) {
      if (owner !== generation) return;
      message = failed(reason);
      if (reason === 'uncertain') {
        editor = null;
        try {
          const latest = await service.list({ search, cursor });
          if (owner !== generation) return;
          inventory = latest;
        } catch {
          if (owner !== generation) return;
        }
      }
    }
    busy = false;
    feedback = message;
    options.announce?.(message);
    render(focusAfter);
  }

  function target(row: PortalCredential) {
    return { credentialRef: row.credentialRef, expectedRevision: row.credentialRevision };
  }
  function mutation(row: PortalCredential) {
    return { ...target(row), mutationId: makeId() };
  }
  function navigate(query: string, after: string | null, history: (string | null)[], initial = false) {
    void run(() => service.list({ search: query, cursor: after }), data => {
      unread = false;
      inventory = data;
      search = query;
      searchDraft = query;
      cursor = after;
      previous = history;
      editor = null;
      return initial ? '' : data.entries.length ? `Showing page ${history.length + 1}.`
        : emptyInventoryMessage();
    }, initial ? 'heading' : 'feedback', reason => {
      // A start ends a save which was stopped while Kareero stayed open.
      const again = unread && safeError(reason) === errors.unavailable;
      unread = true;
      return safeError(reason) + (again ? ' If it still cannot be read, close Kareero and open it again.' : '');
    });
  }

  async function click(event: MouseEvent) {
    const control = event.target instanceof Element
      ? event.target.closest<HTMLButtonElement>('[data-portal-action]') : null;
    if (!control || !host?.contains(control)) return;
    const action = control.dataset.portalAction;
    event.preventDefault();
    if (action === 'back') {
      options.onBack();
      return;
    }
    if (busy) return;
    const row = inventory?.entries.find(entry => entry.credentialRef === control.dataset.ref);
    if (action === 'refresh') navigate(search, cursor, previous);
    if (action === 'next' && inventory?.nextCursor) navigate(search, inventory.nextCursor, [...previous, cursor]);
    if (action === 'previous' && previous.length) navigate(search, previous.at(-1) ?? null, previous.slice(0, -1));
    if (action === 'cancel') {
      const target = editor?.kind === 'policy' || editor?.kind === 'remove'
        ? editor.kind + '-' + editor.row.credentialRef : editor?.kind === 'review' ? 'prepare' : editor?.kind ?? 'heading';
      editor = null;
      render(target);
    }
    if (action === 'add' || action === 'prepare') {
      editor = { kind: action, identity: { origin: '', realm: { kind: 'single' }, account: '' }, decision: 'review' };
      render('editor');
    }
    if (action === 'check' && row) void run(() => service.check(target(row)), checked => {
      update(row.credentialRef, checked);
      return checked ? statusLabel[checked.localStatus] : 'The local sign-in is no longer saved.';
    });
    if (action === 'replace' && row) void run(() => service.replace(mutation(row)), saved => {
      update(row.credentialRef, saved);
      return saved.localStatus === 'cleanup_pending' ? 'Password replaced. Check the previous password cleanup.' : 'Password replaced.';
    });
    if (action === 'enable' && row) void run(() => service.enable({ ...mutation(row), enabled: !row.enabled }), saved => {
      update(row.credentialRef, saved);
      return saved.enabled ? 'Portal sign-in enabled.' : 'Portal sign-in disabled.';
    });
    if (action === 'remove' && row) {
      editor = { kind: 'remove', row };
      render('editor');
    }
    if (action === 'confirm-remove' && editor?.kind === 'remove') {
      const selected = editor.row;
      void run(() => service.remove(mutation(selected)), result => {
        update(selected.credentialRef, result);
        editor = null;
        return result ? 'Sign-in disabled. Check to finish local removal.' : 'Local sign-in removed.';
      });
    }
    if (action === 'policy' && row) {
      editor = { kind: 'policy', row, policy: row.policy, advanced: false };
      render('editor');
    }
    if (action === 'save-policy' && editor?.kind === 'policy') {
      const { row: selected, policy } = editor;
      void run(() => service.setPolicy({ ...mutation(selected), policy }), saved => {
        update(saved.credentialRef, saved);
        editor = null;
        return 'Agent access updated.';
      });
    }
    if (action === 'confirm-stage' && editor?.kind === 'review') {
      const { reviewId } = editor.receipt;
      void run(() => createThenRefresh(() => service.stage({ reviewId })), ({ saved, page }) => {
        if (page) inventory = page;
        update(saved.credentialRef, saved);
        editor = null;
        return 'Registration password prepared on this device.';
      });
    }
  }

  function submit(event: SubmitEvent) {
    if (!(event.target instanceof HTMLFormElement)) return;
    if (event.target.matches('[data-portal-search]')) {
      event.preventDefault();
      if (!busy) {
        searchDraft = String(new FormData(event.target).get('portalSearch') ?? '');
        navigate(searchDraft.trim(), null, []);
      }
      return;
    }
    if (!event.target.matches('[data-portal-form]')) return;
    event.preventDefault();
    if (busy || !editor || (editor.kind !== 'add' && editor.kind !== 'prepare')) return;
    const fields = new FormData(event.target);
    const identity: PortalIdentity = {
      origin: String(fields.get('origin') ?? ''),
      realm: fields.has('tenantMode') ? { kind: 'tenant', key: String(fields.get('tenant') ?? '') } : { kind: 'single' },
      account: String(fields.get('account') ?? ''),
    };
    editor.identity = identity;
    if (editor.kind === 'prepare') {
      editor.decision = fields.get('mode') === 'delegable' ? 'delegable' : 'review';
      const policy = portalPolicy(editor.decision);
      void run(() => service.review({ identity, policy }), receipt => {
        editor = { kind: 'review', receipt };
        return 'Review the exact portal account.';
      }, 'editor');
    } else {
      void run(() => createThenRefresh(() => service.add({ identity, mutationId: makeId() })), ({ saved, page }) => {
        if (page) inventory = page;
        update(saved.credentialRef, saved);
        editor = null;
        return 'Portal sign-in saved on this device.';
      });
    }
  }

  function input(event: Event) {
    if (event.target instanceof HTMLInputElement && event.target.name === 'portalSearch') {
      searchDraft = event.target.value;
    }
  }

  function change(event: Event) {
    const field = event.target;
    if (field instanceof HTMLInputElement && field.name === 'tenantMode') {
      const label = host?.querySelector<HTMLElement>('[data-portal-tenant]');
      if (label) {
        label.hidden = !field.checked;
        const input = label.querySelector('input');
        if (input) input.required = field.checked;
      }
    }
    if (!(field instanceof HTMLSelectElement) || editor?.kind !== 'policy') return;
    const action = field.dataset.portalPolicy;
    if (!decisions.includes(field.value as Decision)) return;
    const value = field.value as Decision;
    const open = host?.querySelector<HTMLDetailsElement>('[data-portal-advanced]')?.open ?? false;
    if (action === 'preset') {
      editor.policy = portalPolicy(value);
      editor.advanced = open;
      render();
      host?.querySelector<HTMLSelectElement>('[data-portal-policy="preset"]')?.focus();
    } else if (action && Object.hasOwn(portalActions, action)) {
      editor.policy = { ...editor.policy, [action]: value };
      editor.advanced = open;
      const preset = host?.querySelector<HTMLSelectElement>('[data-portal-policy="preset"]');
      const mode = policyMode(editor.policy);
      if (preset) preset.innerHTML = choices(mode, mode === 'custom');
    }
  }

  function unmount() {
    generation++;
    host?.removeEventListener('click', click);
    host?.removeEventListener('submit', submit);
    host?.removeEventListener('change', change);
    host?.removeEventListener('input', input);
    host = null;
    inventory = null;
    editor = null;
    feedback = '';
    busy = false;
    search = '';
    searchDraft = '';
    cursor = null;
    previous = [];
    unread = false;
  }

  return {
    mount(container: HTMLElement) {
      unmount();
      host = container;
      host.addEventListener('click', click);
      host.addEventListener('submit', submit);
      host.addEventListener('change', change);
      host.addEventListener('input', input);
      navigate('', null, [], true);
    },
    unmount,
    dispose: unmount,
  };
}
