import { invoke } from '@tauri-apps/api/core';
import type { Invoke } from './local-goals';

/** The employers the person never applies to: the action, the list and its undo. */

type Entry = {
  id: string; goalId: string | null; name: string; domain: string | null;
  board: { authority: string; tenant: string } | null; createdAt: number;
  /** An entry which cannot be read has only its identity and scope. */
  damaged?: boolean;
  /** What of the job on this screen the entry matches. */
  matches?: 'job' | 'board' | 'domain' | 'name';
};
type Listed = {
  entries: Entry[];
  job: { name: string | null; domain: string | null; board: Entry['board'] } | null;
};
export type NeverApplyOptions = {
  goalId: string; vacancyId?: string; recipient?: string; call?: Invoke;
  /** The vacancy or employer this job's button belongs to, for its spoken name. */
  label?: string;
};
type Draft = { open: boolean; name: string | null; domain: string | null; scope: '' | 'goal' | 'all'; board: boolean };

const command = 'manage_employer_exclusions';
const boards: Record<string, string> = {
  greenhouse: 'Greenhouse', lever: 'Lever', lever_eu: 'Lever (Europe)', smartrecruiters: 'SmartRecruiters',
};
const boardName = (board: NonNullable<Entry['board']>) => boards[board.authority] ?? board.authority;
const matched = {
  job: 'matches this job', board: 'matches this job’s job board account',
  domain: 'matches this job by web domain', name: 'matches this job by name',
};
const answer = 'This job is not from an excluded employer';
const refusals = {
  employer_excluded: 'An exclusion of yours covers this application, so Kareero sent nothing and filled in nothing. To see your exclusions, open “Never apply to this employer” for this job, which marks those matching the saved job, or “Excluded employers” on its goal. Then allow that employer again.',
  employer_match_needs_answer: `This employer has a name like one you excluded, so Kareero sent nothing. If it is a different employer, choose “${answer}” for this job, then try again.`,
  employer_unknown: `This job does not name its employer and you excluded at least one, so Kareero sent nothing. If it is none of them, choose “${answer}” for this job, then try again.`,
  employer_exclusions_unavailable: 'Kareero could not read your excluded employers, so it sent nothing. Open “Excluded employers” on the goal, or “Never apply to this employer” for this job, remove any entry which cannot be read, then try again. If the list does not open, close Kareero and open it again.',
};
export type ExclusionRefusal = keyof typeof refusals;
export const exclusionRefusalCodes = Object.keys(refusals) as ExclusionRefusal[];
export const exclusionRefusals: Record<ExclusionRefusal, string> = refusals;
export const exclusionRefusal = (code: unknown): string | undefined =>
  typeof code === 'string' && Object.hasOwn(refusals, code) ? refusals[code as ExclusionRefusal] : undefined;

const stoppedSubmissions: Record<ExclusionRefusal, string> = {
  employer_excluded: 'An exclusion of yours covers this application',
  employer_match_needs_answer: 'This employer has a name like one you excluded',
  employer_unknown: 'This job does not name its employer and you excluded at least one',
  employer_exclusions_unavailable: 'Kareero could not read your excluded employers',
};
/** A filled form cannot be submitted by Kareero a second time, so only the person can finish it. */
export const submissionRefusal = (code: unknown, applied = false): string | undefined =>
  exclusionRefusal(code) && `${stoppedSubmissions[code as ExclusionRefusal]}, so Kareero did not submit the form and will not submit it. What it filled in is still in your browser. ` +
  (applied ? 'An application for this job is already recorded, so do not submit it there as well.'
    : 'If you still want to apply, submit it there yourself.');

const problems: Record<string, string> = {
  validation: 'Enter the employer’s name.',
  employer_domain_shared: 'That site hosts many employers or provides public mail, so it cannot identify one. Clear the web domain or enter the employer’s own.',
  employer_domain_invalid: 'Enter a web domain such as example.org, or leave it empty.',
  employer_exclusion_limit: 'The list is full. Allow an employer again before adding another.',
  employer_exclusions_unavailable: 'Kareero could not read your excluded employers. Nothing is sent while this lasts. Close Kareero and open it again.',
};
/** What was typed stays for as long as the app runs, also when the page is drawn again. */
const drafts = new Map<string, Draft>();
/** How each field reads the shared draft again, so that two panels of one job show the same. */
const readsDraft = new WeakMap<HTMLInputElement, () => void>();
/** How each panel shows a list which another panel of its job has just saved. */
const takesList = new WeakMap<Element, (entries: Entry[]) => void>();
let nextId = 0;

/** Whether the person's word about this one job would let it through. */
export const asksAboutEmployer = (code: unknown) =>
  code === 'employer_match_needs_answer' || code === 'employer_unknown';

const answered = 'Saved for this job only. Try again. A match on the job itself, its job board account or its web domain is still refused.';

/** The answer, placed beside the refusal which asks for it. */
export function createEmployerAnswer(doc: Document, options: Omit<NeverApplyOptions, 'recipient' | 'label'> & { vacancyId: string }): HTMLElement {
  const call = options.call ?? invoke;
  const root = doc.createElement('div');
  root.className = 'never-apply-answer';
  const status = doc.createElement('p');
  status.className = 'supporting';
  status.setAttribute('aria-live', 'polite');
  const button = doc.createElement('button');
  button.type = 'button';
  button.className = 'button button-secondary';
  button.textContent = answer;
  let busy = false;
  button.onclick = async () => {
    if (busy) return;
    busy = true;
    try {
      const result = await call(command, { input: { action: 'allow_job', goalId: options.goalId, vacancyId: options.vacancyId } });
      if (!listed(result)) throw new Error();
      status.textContent = answered;
    } catch {
      status.textContent = 'Kareero could not save this answer. Try again.';
    } finally {
      busy = false;
    }
  };
  root.append(button, status);
  return root;
}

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
  // The other panels of this job which are on the page.
  const others = () => Array.from(doc.querySelectorAll<HTMLElement>('[data-never-apply]'))
    .filter(other => other !== root && other.dataset.neverApply === key);
  // Show in every panel of this job what was last typed or chosen in one.
  const share = () => {
    for (const input of doc.querySelectorAll('input')) {
      if (input.closest<HTMLElement>('[data-never-apply]')?.dataset.neverApply === key) readsDraft.get(input)?.();
    }
  };
  root.dataset.neverApply = key;
  // A panel which was away while another was typed in catches up when it is used.
  root.addEventListener('focusin', () => {
    for (const input of root.querySelectorAll('input')) readsDraft.get(input)?.();
  });
  const toggle = button(options.vacancyId ? 'Never apply to this employer' : 'Excluded employers', () => {
    // Two panels for one job share what is typed; each opens and closes itself.
    draft.open = !!panel.hidden;
    draw();
    if (draft.open) void run({ action: 'list' });
  });
  const panel = element('div');
  panel.id = 'never-apply-' + id;
  toggle.setAttribute('aria-controls', panel.id);
  if (options.label) toggle.setAttribute('aria-label', toggle.textContent + ' · ' + options.label);
  const status = element('p', '', 'supporting');
  // Announced politely without becoming the page's own status line.
  status.setAttribute('aria-live', 'polite');
  const body = element('div');
  const listing = element('div');
  // A place for the focus when an action redraws the button which held it.
  status.tabIndex = -1;
  panel.append(element('p', 'Kareero will not send applications to an excluded employer or fill in its forms. Its jobs may still appear. Kareero cannot recognise an employer which a listing does not name, or one under another name, job board account and web domain. While any exclusion applies, a recurring approval for new employers which accepts any email domain waits.'), body, status);
  root.append(toggle, panel);

  async function run(input: Record<string, unknown>, done = '') {
    busy = true;
    status.textContent = 'Reading your excluded employers…';
    const held = root.contains(doc.activeElement);
    // What an exclusion is saved from: only that is cleared once it is saved.
    const sent = { name: draft.name, domain: draft.domain, scope: draft.scope };
    try {
      const job = input.action === 'list'
        ? { vacancyId: options.vacancyId ?? null, recipient: options.recipient ?? null } : {};
      const result = await call(command, { input: { ...input, ...job, goalId: options.goalId } });
      if (!listed(result)) throw new Error();
      // Saving and removing answer with the list alone; what the job says stays.
      state = { entries: result.entries, job: result.job ?? state?.job ?? null };
      if (input.action === 'add') {
        if (draft.name === sent.name) draft.name = null;
        if (draft.domain === sent.domain) draft.domain = null;
        if (draft.scope === sent.scope) draft.scope = '';
      }
      status.textContent = done;
      draw();
      if (input.action === 'add') share();
      if (input.action === 'add' || input.action === 'remove') {
        for (const other of others()) takesList.get(other)?.(result.entries);
      }
      // Only a focus which was lost with what was redrawn comes here.
      if (held && (!doc.activeElement || doc.activeElement === doc.body)) status.focus();
    } catch (error) {
      const code = (error as { code?: unknown } | null)?.code;
      status.textContent = typeof code === 'string' && problems[code]
        ? problems[code] : 'Kareero could not confirm this. What you typed is still here. Try again.';
    } finally {
      busy = false;
    }
  }

  function field(label: string, value: () => string, change: (value: string) => void) {
    const wrapper = element('label', label);
    const input = element('input');
    input.type = 'text';
    input.value = value();
    input.maxLength = 200;
    input.oninput = () => { change(input.value); share(); };
    readsDraft.set(input, () => { if (input.value !== value()) input.value = value(); });
    wrapper.append(input);
    return wrapper;
  }

  function choice(type: 'radio' | 'checkbox', label: string, checked: () => boolean, change: (checked: boolean) => void) {
    const wrapper = element('label');
    const input = element('input');
    input.type = type;
    if (type === 'radio') input.name = 'never-apply-scope-' + id;
    input.checked = checked();
    input.onchange = () => { change(input.checked); share(); };
    readsDraft.set(input, () => { input.checked = checked(); });
    wrapper.append(input, ' ' + label);
    return wrapper;
  }

  // Only the list changes, so the fields and whatever has the focus stay.
  takesList.set(root, entries => {
    if (!state) return;
    // The save answered without what each entry matches of this job.
    const known = new Map(state.entries.map(entry => [entry.id, entry.matches]));
    state = { job: state.job, entries: entries.map(entry => ({ ...entry, matches: entry.matches ?? known.get(entry.id) })) };
    const focused = doc.activeElement;
    const held = listing.contains(focused);
    const entry = (focused as HTMLElement | null)?.dataset.entry;
    drawList();
    if (!held) return;
    const same = Array.from(listing.querySelectorAll('button')).find(node => node.dataset.entry === entry);
    (same ?? status).focus();
  });

  function drawList() {
    listing.replaceChildren();
    if (!state) return;
    const { entries } = state;
    const list = element('ul');
    const names = new Map<HTMLButtonElement, { label: string; board: string }>();
    for (const entry of entries) {
      const scoped = entry.goalId ? 'This goal' : 'All my goals';
      const name = entry.damaged ? 'An exclusion which cannot be read' : entry.name;
      const row = element('li', (entry.damaged
        ? [name, scoped, 'nothing is sent while it is here, and removing it ends what it excluded']
        : [name, scoped, entry.domain, entry.board && `${boardName(entry.board)} board ${entry.board.tenant}`,
          'saved ' + new Date(entry.createdAt * 1000).toLocaleDateString(), entry.matches && matched[entry.matches]]
      ).filter(Boolean).join(' · ') + ' ');
      const remove = button('Allow this employer again', () => void run({ action: 'remove', id: entry.id },
        'Removed. Vacancies which automatic sending already passed by are not sent later.'));
      remove.dataset.entry = entry.id;
      // Two entries of one name are told apart by where and for what they apply.
      const namesake = entries.some(other => other !== entry && other.name === entry.name);
      names.set(remove, {
        label: entry.damaged ? 'Remove the unreadable exclusion'
          : [`Allow ${name} again`, ...(namesake ? [scoped, entry.domain] : [])].filter(Boolean).join(', '),
        board: entry.board ? `${boardName(entry.board)} board ${entry.board.tenant}` : '',
      });
      row.append(remove);
      list.append(row);
    }
    // Buttons which would read alike add the job board account, and then a number.
    const count = (all: string[], one: string) => all.filter(other => other === one).length;
    const plain = [...names.values()].map(item => item.label);
    for (const item of names.values()) {
      if (item.board && count(plain, item.label) > 1) item.label += `, ${item.board}`;
    }
    const all = [...names.values()].map(item => item.label);
    const seen: string[] = [];
    for (const [remove, { label }] of names) {
      seen.push(label);
      remove.setAttribute('aria-label',
        count(all, label) > 1 ? `${label}, ${count(seen, label)} of ${count(all, label)}` : label);
    }
    listing.append(entries.length ? list : element('p', 'No employer is excluded for this goal.'));
    if (options.vacancyId && entries.length) {
      const allow = button(answer, () => void run({ action: 'allow_job', vacancyId: options.vacancyId }, answered));
      allow.dataset.entry = 'answer';
      listing.append(allow);
    }
  }

  function draw() {
    panel.hidden = !draft.open;
    toggle.setAttribute('aria-expanded', String(draft.open));
    body.replaceChildren();
    if (!state) return;
    const { job } = state;
    drawList();
    body.append(listing);
    const form = element('form');
    const scope = element('fieldset');
    scope.append(element('legend', 'Exclude for'),
      choice('radio', 'This goal', () => draft.scope === 'goal', on => { if (on) draft.scope = 'goal'; }),
      choice('radio', 'All my goals', () => draft.scope === 'all', on => { if (on) draft.scope = 'all'; }));
    form.append(
      field('Employer name', () => draft.name ?? job?.name ?? '', value => { draft.name = value; }),
      field('Web domain (optional, only the employer’s own)', () => draft.domain ?? job?.domain ?? '', value => { draft.domain = value; }),
    );
    if (job?.board) {
      form.append(choice('checkbox', `Also the ${boardName(job.board)} job board account ${job.board.tenant}`,
        () => draft.board, on => { draft.board = on; }));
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
