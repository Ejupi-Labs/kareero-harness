import { invoke } from '@tauri-apps/api/core';
import type { Invoke } from './local-goals';

/** The employers the person never applies to: the action, the list and its undo. */

type Entry = {
  id: string; goalId: string | null; name: string; domain: string | null;
  board: { authority: string; tenant: string } | null; createdAt: number;
};
type Listed = {
  entries: Entry[];
  job: { name: string | null; domain: string | null; board: Entry['board'] } | null;
};
export type NeverApplyOptions = { goalId: string; vacancyId?: string; recipient?: string; call?: Invoke };
type Draft = { open: boolean; name: string | null; domain: string | null; scope: '' | 'goal' | 'all'; board: boolean };

const command = 'manage_employer_exclusions';
const refusals = {
  employer_excluded: 'You chose never to apply to this employer, so Kareero sent nothing and filled in nothing. You can allow it again under Excluded employers.',
  employer_match_needs_answer: 'This employer has a name like one you excluded, so Kareero sent nothing. If it is a different employer, open Excluded employers, say that this job is not from one, then try again.',
  employer_unknown: 'This job does not name its employer and you excluded at least one, so Kareero sent nothing. If it is none of them, open Excluded employers, say that this job is not from one, then try again.',
  employer_exclusions_unavailable: 'Kareero could not read your excluded employers, so it sent nothing. Close Kareero, open it again and retry.',
};
export type ExclusionRefusal = keyof typeof refusals;
export const exclusionRefusalCodes = Object.keys(refusals) as ExclusionRefusal[];
export const exclusionRefusals: Record<ExclusionRefusal, string> = refusals;
export const exclusionRefusal = (code: unknown): string | undefined =>
  typeof code === 'string' && Object.hasOwn(refusals, code) ? refusals[code as ExclusionRefusal] : undefined;

const problems: Record<string, string> = {
  validation: 'Enter the employer’s name.',
  employer_domain_shared: 'That site hosts many employers or provides public mail, so it cannot identify one. Clear the web domain or enter the employer’s own.',
  employer_domain_invalid: 'Enter a web domain such as example.org, or leave it empty.',
  employer_exclusion_limit: 'The list is full. Allow an employer again before adding another.',
  employer_exclusions_unavailable: 'Kareero could not read your excluded employers. Nothing is sent while this lasts. Close Kareero and open it again.',
};
/** What was typed stays for as long as the app runs, also when the page is drawn again. */
const drafts = new Map<string, Draft>();
let nextId = 0;

const listed = (value: unknown): value is Listed =>
  !!value && typeof value === 'object' && Array.isArray((value as Listed).entries);

export function createNeverApply(doc: Document, options: NeverApplyOptions): HTMLElement {
  const call = options.call ?? invoke;
  const key = JSON.stringify([options.goalId, options.vacancyId ?? null]);
  const draft: Draft = drafts.get(key) ?? { open: false, name: null, domain: null, scope: '', board: true };
  drafts.set(key, draft);
  const id = ++nextId;
  let state: Listed | null = null;
  let busy = false;

  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, className?: string) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  }
  function button(label: string, action: () => void) {
    const node = element('button', label, 'button button-secondary');
    node.type = 'button';
    node.onclick = () => { if (!busy) action(); };
    return node;
  }

  const root = element('div', undefined, 'never-apply');
  const toggle = button(options.vacancyId ? 'Never apply to this employer' : 'Excluded employers', () => {
    draft.open = !draft.open;
    draw();
    if (draft.open) void run({ action: 'list' });
  });
  const panel = element('div');
  panel.id = 'never-apply-' + id;
  toggle.setAttribute('aria-controls', panel.id);
  const status = element('p', '', 'supporting');
  // Announced politely without becoming the page's own status line.
  status.setAttribute('aria-live', 'polite');
  const body = element('div');
  panel.append(element('p', 'Kareero will not send applications to an excluded employer or fill in its forms. Its jobs may still appear. Kareero cannot recognise an employer which a listing does not name, or one under another name, job board account and web domain.'), body, status);
  root.append(toggle, panel);

  async function run(input: Record<string, unknown>, done = '') {
    busy = true;
    status.textContent = 'Reading your excluded employers…';
    try {
      const job = input.action === 'list'
        ? { vacancyId: options.vacancyId ?? null, recipient: options.recipient ?? null } : {};
      const result = await call(command, { input: { ...input, ...job, goalId: options.goalId } });
      if (!listed(result)) throw new Error();
      // Saving and removing answer with the list alone; what the job says stays.
      state = { entries: result.entries, job: result.job ?? state?.job ?? null };
      if (input.action === 'add') { draft.name = null; draft.domain = null; draft.scope = ''; }
      status.textContent = done;
      draw();
    } catch (error) {
      const code = (error as { code?: unknown } | null)?.code;
      status.textContent = typeof code === 'string' && problems[code]
        ? problems[code] : 'Kareero could not confirm this. What you typed is still here. Try again.';
    } finally {
      busy = false;
    }
  }

  function field(label: string, value: string, change: (value: string) => void) {
    const wrapper = element('label', label);
    const input = element('input');
    input.type = 'text';
    input.value = value;
    input.maxLength = 200;
    input.oninput = () => change(input.value);
    wrapper.append(input);
    return wrapper;
  }

  function choice(type: 'radio' | 'checkbox', label: string, checked: boolean, change: (checked: boolean) => void) {
    const wrapper = element('label');
    const input = element('input');
    input.type = type;
    if (type === 'radio') input.name = 'never-apply-scope-' + id;
    input.checked = checked;
    input.onchange = () => change(input.checked);
    wrapper.append(input, ' ' + label);
    return wrapper;
  }

  function draw() {
    panel.hidden = !draft.open;
    toggle.setAttribute('aria-expanded', String(draft.open));
    body.replaceChildren();
    if (!state) return;
    const { entries, job } = state;
    const list = element('ul');
    for (const entry of entries) {
      const row = element('li', [entry.name, entry.goalId ? 'This goal' : 'All my goals', entry.domain,
        entry.board && `${entry.board.authority} board ${entry.board.tenant}`,
        'saved ' + new Date(entry.createdAt * 1000).toLocaleDateString()].filter(Boolean).join(' · ') + ' ');
      const remove = button('Allow this employer again', () => void run({ action: 'remove', id: entry.id },
        'Removed. Vacancies which automatic sending already passed by are not sent later.'));
      remove.setAttribute('aria-label', `Allow ${entry.name} again`);
      row.append(remove);
      list.append(row);
    }
    body.append(entries.length ? list : element('p', 'No employer is excluded for this goal.'));
    if (options.vacancyId && entries.length) {
      body.append(button('This job is not from an excluded employer', () => void run(
        { action: 'allow_job', vacancyId: options.vacancyId },
        'Saved for this job only. Try again. A match on the job itself, its job board account or its web domain is still refused.')));
    }
    const form = element('form');
    const scope = element('fieldset');
    scope.append(element('legend', 'Exclude for'),
      choice('radio', 'This goal', draft.scope === 'goal', on => { if (on) draft.scope = 'goal'; }),
      choice('radio', 'All my goals', draft.scope === 'all', on => { if (on) draft.scope = 'all'; }));
    form.append(
      field('Employer name', draft.name ?? job?.name ?? '', value => { draft.name = value; }),
      field('Web domain (optional, only the employer’s own)', draft.domain ?? job?.domain ?? '', value => { draft.domain = value; }),
    );
    if (job?.board) {
      form.append(choice('checkbox', `Also the ${job.board.authority} job board account ${job.board.tenant}`,
        draft.board, on => { draft.board = on; }));
    }
    const save = element('button', 'Save exclusion', 'button button-secondary');
    save.type = 'submit';
    form.append(scope, save);
    form.onsubmit = event => {
      event.preventDefault();
      if (busy) return;
      if (!draft.scope) { status.textContent = 'Choose This goal or All my goals.'; return; }
      void run({
        action: 'add', name: draft.name ?? job?.name ?? '', domain: (draft.domain ?? job?.domain ?? '') || null,
        allGoals: draft.scope === 'all', vacancyId: options.vacancyId ?? null,
        includeBoard: !!job?.board && draft.board,
      }, 'Saved. An application already being sent, or a form already filled in your browser, is not taken back.');
    };
    body.append(form);
  }

  draw();
  if (draft.open) void run({ action: 'list' });
  return root;
}
