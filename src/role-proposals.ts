import { invoke } from '@tauri-apps/api/core';
import { isGoalId } from './local-goals';

export type LocalRoleModel = { port: number; name: string; identity: string };
type Field = 'title' | 'aim';
type Evidence = { field: Field; text: string };
type Review = { goalId: string; reviewId: string; model: LocalRoleModel; fields: Evidence[] };
type Phrase = { field: Field; quote: string };
type Proposal = { goalId: string; reviewId: string; terms: string; phrases: Phrase[] };
type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
const obj = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const field = (v: unknown): v is Field => v === 'title' || v === 'aim';
export const isLocalRoleModel = (v: unknown): v is LocalRoleModel =>
  obj(v) &&
  typeof v.port === 'number' &&
  Number.isInteger(v.port) &&
  v.port > 0 &&
  v.port <= 65535 &&
  typeof v.name === 'string' &&
  v.name.length > 0 &&
  v.name.length <= 256 &&
  typeof v.identity === 'string' &&
  /^[a-f0-9]{64}$/u.test(v.identity);
const sameModel = (a: LocalRoleModel, b: LocalRoleModel) => a.name === b.name && a.port === b.port && a.identity === b.identity;
function validReview(v: unknown, goalId: string, selection: LocalRoleModel, includeAim: boolean): v is Review {
  if (
    !obj(v) ||
    v.goalId !== goalId ||
    !isGoalId(v.reviewId) ||
    !isLocalRoleModel(v.model) ||
    !sameModel(v.model, selection) ||
    !Array.isArray(v.fields) ||
    v.fields.length < 1 ||
    v.fields.length > 2
  )
    return false;
  return v.fields.every(
    (e, i) =>
      obj(e) &&
      typeof e.text === 'string' &&
      e.text.trim() !== '' &&
      (i === 0 ? e.field === 'title' : includeAim && e.field === 'aim'),
  );
}
function validProposal(v: unknown, r: Review): v is Proposal {
  if (
    !obj(v) ||
    v.goalId !== r.goalId ||
    v.reviewId !== r.reviewId ||
    typeof v.terms !== 'string' ||
    !Array.isArray(v.phrases) ||
    v.phrases.length < 1 ||
    v.phrases.length > 4 ||
    new TextEncoder().encode(v.terms).length > 200 ||
    v.terms.split(/\s+/u).length > 12
  )
    return false;
  return (
    v.phrases.every(
      (p) =>
        obj(p) &&
        field(p.field) &&
        typeof p.quote === 'string' &&
        !!p.quote.trim() &&
        r.fields.some((e) => e.field === p.field && e.text.includes(String(p.quote))),
    ) && v.phrases.map((p) => p.quote).join(' ') === v.terms
  );
}
const label = (name: Field) => (name === 'title' ? 'Goal title' : 'Goal aim');
function failure(e: unknown): string {
  switch (e) {
    case 'model_changed':
      return 'The running model changed. Check the server and choose it again.';
    case 'incompatible_model':
      return 'This server did not report one loaded llama.cpp GGUF model.';
    case 'unusable_output':
      return 'The model returned no usable phrases grounded in the selected goal text.';
    case 'model_abstained':
      return 'The model did not select a role phrase. You can enter or edit your search terms.';
    case 'no_source_phrase':
      return 'The selected goal fields contain no eligible role phrase. You can enter your search terms.';
    case 'stale_review':
      return 'The goal, choice or review changed. Review the current input again.';
    case 'store_unavailable':
      return 'Kareero could not read or save the local model choice.';
    default:
      return 'The local model is unavailable. You can still enter role terms yourself.';
  }
}

export function mountRoleProposals(
  host: HTMLElement,
  goalId: string,
  terms: HTMLInputElement,
  call: Call = invoke,
) {
  const d = host.ownerDocument;
  const make = <K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) => {
    const n = d.createElement(tag);
    if (text !== undefined) n.textContent = text;
    return n;
  };
  const button = (text: string, go: () => void) => {
    const b = make('button', text);
    b.type = 'button';
    b.className = 'button button-secondary';
    b.addEventListener('click', go);
    return b;
  };
  const group = make('details'),
    summary = make('summary', 'Suggest role terms'),
    body = make('div'),
    status = make('p');
  status.setAttribute('role', 'status');
  group.append(summary, body, status);
  host.append(group);
  let live = true,
    version = 0,
    selected: LocalRoleModel | null = null,
    review: Review | null = null,
    includeAim = false,
    tracksTerms = false;
  const active = (token: number) => live && group.open && version === token;
  const manualBrief = terms.form ?? terms;
  let draftRevision = 0;
  function cancel() {
    version++;
    tracksTerms = false;
    if (review) void call('dismiss_goal_proposal', { goalId, reviewId: review.reviewId }).catch(() => {});
    review = null;
  }
  function focusIfOwned(target: HTMLElement) {
    if (d.activeElement === d.body || group.contains(d.activeElement)) target.focus();
  }
  function showSetup(message = '', moveFocus = false) {
    tracksTerms = false;
    body.replaceChildren();
    status.textContent = message;
    if (selected) {
      body.append(
        make('p', 'Selected for this goal: ' + selected.name + ' at http://127.0.0.1:' + selected.port + '.'),
      );
      const aim = make('input');
      aim.type = 'checkbox';
      aim.checked = includeAim;
      aim.addEventListener('change', () => {
        includeAim = aim.checked;
      });
      const line = make('label');
      line.append(aim, ' Include the saved aim when available');
      const view = button('Review model input', () => void prepare());
      body.append(
        line,
        view,
        button('Change model', () => {
          cancel();
          configure();
        }),
      );
      if (moveFocus) focusIfOwned(view);
    } else {
      const select = button('Choose a local model', configure);
      body.append(make('p', 'Use a llama.cpp server you already run on this computer.'), select);
      if (moveFocus) focusIfOwned(select);
    }
  }
  function configure() {
    cancel();
    status.textContent = '';
    const port = make('input');
    port.type = 'number';
    port.min = '1';
    port.max = '65535';
    port.value = String(selected?.port ?? 8080);
    const line = make('label', 'Local server port ');
    line.append(port);
    const previous = button('Back', () => {
      cancel();
      showSetup('', true);
    });
    const check = button('Check server', async () => {
      const n = port.valueAsNumber;
      if (!Number.isInteger(n) || n < 1 || n > 65535) {
        status.textContent = 'Enter a port between 1 and 65535.';
        port.focus();
        return;
      }
      const token = ++version;
      check.disabled = true;
      port.readOnly = true;
      status.textContent = 'Checking local model metadata…';
      try {
        const found = await call('inspect_goal_model', { goalId, port: n });
        if (!active(token)) return;
        if (!isLocalRoleModel(found) || found.port !== n) throw 'incompatible_model';
        const choose = button('Use this model for this goal', async () => {
          const key = ++version;
          choose.disabled = true;
          status.textContent = 'Saving the model choice on this device…';
          try {
            await call('select_goal_model', { goalId, model: found });
            if (active(key)) {
              selected = found;
              showSetup('Model selected.', true);
            }
          } catch (e) {
            if (active(key)) {
              configure();
              status.textContent = failure(e);
            }
          }
        });
        body.replaceChildren(make('p', found.name + ' at http://127.0.0.1:' + n), choose, previous);
        status.textContent = '';
        focusIfOwned(choose);
      } catch (e) {
        if (active(token)) {
          check.disabled = false;
          port.readOnly = false;
          status.textContent = failure(e);
          focusIfOwned(check);
        }
      }
    });
    body.replaceChildren(
      make('p', 'Use a trusted single-model llama.cpp server on 127.0.0.1. Checking sends no goal text.'),
      line,
      check,
      previous,
    );
    focusIfOwned(port);
  }
  async function prepare() {
    if (!selected) return;
    cancel();
    tracksTerms = true;
    const token = version;
    const choice = selected;
    body.replaceChildren();
    status.textContent = 'Reading your selected goal fields…';
    try {
      const r = await call('review_goal_proposal', { goalId, includeAim });
      if (!validReview(r, goalId, choice, includeAim)) throw 'stale_review';
      if (!active(token)) {
        void call('dismiss_goal_proposal', { goalId, reviewId: r.reviewId }).catch(() => {});
        return;
      }
      review = r;
      const dl = make('dl');
      dl.className = 'vacancy-facts';
      for (const e of r.fields) dl.append(make('dt', label(e.field)), make('dd', e.text));
      const generate = button('Generate proposal', () => void generateProposal(r));
      body.replaceChildren(
        make('h3', 'Review model input'),
        make(
          'p',
          'Send these fields and a numbered list of their words to ' +
            r.model.name +
            ' at http://127.0.0.1:' +
            r.model.port +
            ' to choose a role phrase or decline.',
        ),
        dl,
        generate,
        button('Cancel', () => {
          cancel();
          showSetup('Input review closed.', true);
        }),
      );
      status.textContent = '';
      focusIfOwned(generate);
    } catch (e) {
      if (active(token)) showSetup(failure(e), true);
    }
  }
  async function generateProposal(r: Review) {
    if (review !== r) return;
    review = null;
    const token = ++version,
      original = terms.value,
      revision = draftRevision;
    body.replaceChildren(
      button('Stop waiting', () => {
        cancel();
        showSetup('You can keep editing the brief.', true);
      }),
    );
    status.textContent = 'Waiting for the local model…';
    try {
      const out = await call('generate_goal_proposal', { goalId, reviewId: r.reviewId });
      if (!active(token)) return;
      if (!validProposal(out, r)) throw 'unusable_output';
      const sources = make('ul');
      for (const p of out.phrases) sources.append(make('li', label(p.field) + ' · “' + p.quote + '”'));
      const use = button('Use these terms', () => {
        if (!active(token) || draftRevision !== revision || terms.value !== original) {
          cancel();
          showSetup('Your role terms changed. Review a new proposal.', true);
          return;
        }
        cancel();
        terms.value = out.terms;
        terms.dispatchEvent(new Event('input', { bubbles: true }));
        showSetup('Proposed terms added. You can edit them before reviewing the search.');
        terms.focus();
      });
      body.replaceChildren(
        make('h3', 'Proposed role terms'),
        make('p', out.terms),
        sources,
        use,
        button('Reject proposal', () => {
          cancel();
          showSetup('Proposal rejected. Your terms are unchanged.');
          terms.focus();
        }),
      );
      status.textContent = '';
      focusIfOwned(use);
    } catch (e) {
      if (active(token)) showSetup(failure(e), true);
    }
  }
  function edited(event: Event) {
    if (event.target instanceof Node && group.contains(event.target)) return;
    draftRevision++;
    if (!group.open || !live) return;
    if (tracksTerms) {
      cancel();
      showSetup('Your role terms changed. Review again for a new proposal.');
    }
  }
  manualBrief.addEventListener('input', edited);
  manualBrief.addEventListener('change', edited);
  group.addEventListener('toggle', async () => {
    cancel();
    body.replaceChildren();
    status.textContent = '';
    if (!group.open || !live) return;
    const token = version;
    try {
      const saved = await call('get_goal_model', { goalId });
      if (!active(token)) return;
      if (saved !== null && !isLocalRoleModel(saved)) throw 'store_unavailable';
      selected = saved;
      showSetup();
    } catch (e) {
      if (active(token)) {
        selected = null;
        showSetup(failure(e));
      }
    }
  });
  return {
    dispose() {
      live = false;
      cancel();
      manualBrief.removeEventListener('input', edited);
      manualBrief.removeEventListener('change', edited);
    },
  };
}
