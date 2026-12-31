import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { isGoalId } from './local-goals';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import { holdTypedForm } from './unsaved-wording-departure';

type Grant = {
  id: string;
  goalId: string;
  terms: string;
  intervalMinutes: number;
  attemptCap: number;
  used: number;
  status: 'granted' | 'enabled' | 'paused' | 'revoked';
  revision: number;
  nextDue: number | null;
};
type Entry = {
  terms: string;
  started: number;
  finished: number | null;
  trigger: string;
  status: string;
  newCount: number;
};
type Finding = {
  terms: string;
  discoveredAt: number;
  listing: { title: string; source: string; observedAt: string; originalUrl: string | null };
};
type View = { goalId: string; grant: Grant | null; attempts: Entry[]; findings: Finding[] };
type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
type Draft = { terms: string; intervalMinutes: number; attemptCap: number; grantId: string };
type ReviewedGrant = { goalId: string; grantId: string; reviewId: string };
type Review = { reviewId: string; goalTitle: string; input: Draft & { goalId: string; scope: string } };
const scope = 'goal_saved_listings';
const source =
  'Panta listings kept for this goal and browser listings already attached to this goal on this device.';
const limits =
  'Search runs while Kareero is open. On return it checks once for missed intervals. Each check uses one attempt, even if it is interrupted.';
const when = (seconds: number) => new Date(seconds * 1000).toLocaleString();
const interval = (mins: number) =>
  mins === 1440 ? 'Every day' : mins === 60 ? 'Every hour' : mins === 1 ? 'Every minute' : 'Every 15 minutes';
const statusLabel = {
  granted: 'Granted · recurrence off',
  enabled: 'Recurring search on',
  paused: 'Paused',
  revoked: 'Revoked',
};

export function mountLocalSearchSchedule(
  host: HTMLElement,
  goal: { id: string; title: string },
  call: Call = invoke,
  workspace?: Pick<CvDraftWorkspace, 'holdLeave'>,
) {
  const doc = host.ownerDocument;
  const el = <K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) => {
    const n = doc.createElement(tag);
    if (text !== undefined) n.textContent = text;
    return n;
  };
  const panel = el('details'),
    summary = el('summary', 'Local search schedule'),
    body = el('div'),
    status = el('p');
  status.setAttribute('role', 'status');
  panel.append(summary, body, status);
  host.append(panel);
  let live = true,
    sequence = 0,
    mode: 'home' | 'edit' | 'review' = 'home',
    busy = false;
  let draft: Draft | null = null,
    reviewed: ReviewedGrant | null = null,
    manualIntent: string | null = null,
    unlisten: (() => void) | undefined;
  // What the form holds until permission is recorded or the person cancels it.
  const blank = { terms: '', minutes: '60', cap: '5' };
  // The entries of a permission being recorded are on their way to storage.
  let typed: typeof blank | null = null, recording: string | null = null;
  const hasEntries = () => !!typed && (typed.terms.trim() !== '' || typed.minutes !== blank.minutes || typed.cap !== blank.cap);
  const unsaved = holdTypedForm({
    host, panel, identity: 'local-search', workspace,
    unsaved: () => hasEntries() && JSON.stringify(typed) !== recording,
    typed: () => typed,
    fallback() {
      panel.open = true;
      if (mode === 'home') edit();
      // A review returns to its way back, never to the button which records the permission.
      return body.querySelector<HTMLElement>(mode === 'review' ? '[data-schedule-action="Edit settings"]' : 'input, button');
    },
  });
  function button(label: string, fn: () => void) {
    const b = el('button', label);
    b.type = 'button';
    b.className = 'button button-secondary';
    b.dataset.scheduleAction = label;
    b.addEventListener('click', fn);
    return b;
  }
  function dismissReview() {
    const old = reviewed;
    reviewed = null;
    if (old) void call('dismiss_local_search_grant', { input: old }).catch(() => {});
  }
  function explain(text: string) {
    status.textContent = text;
  }
  function label(text: string, control: HTMLElement) {
    const l = el('label', text + ' ');
    l.append(control);
    return l;
  }
  function focusFirst() {
    body.querySelector<HTMLElement>('input,button')?.focus();
  }
  function error(e: unknown) {
    if (e === 'grant_unavailable') return 'This grant is paused, revoked or has reached its cap.';
    if (e === 'stale_grant' || e === 'already_granted')
      return 'The saved grant has changed. Check its current settings.';
    if (e === 'invalid_grant') return 'Enter up to 12 title words and a cap from 1 to 100.';
    return 'Kareero could not confirm this local action. Read the saved status before starting another check.';
  }
  async function perform(command: string, args: Record<string, unknown>, success: string) {
    if (busy) return;
    busy = true;
    const sent = command === 'grant_local_search' ? JSON.stringify(typed) : null;
    if (sent) recording = sent;
    const token = ++sequence;
    explain('Checking local records…');
    try {
      await call(command, args);
      if (sent) {
        recording = null;
        // Words typed since the permission was sent stay.
        if (JSON.stringify(typed) === sent) {
          typed = null;
          // A reopened section showed these words again, so it now shows what was saved.
          if (live && token !== sequence && panel.open && mode !== 'home') {
            dismissReview();
            draft = null;
            mode = 'home';
            busy = false;
            ++sequence;
            void refresh(success, true);
          }
        }
      }
      if (!live || token !== sequence) return;
      if (command === 'check_saved_listings') manualIntent = null;
      draft = null;
      mode = 'home';
      busy = false;
      await refresh(success, true);
    } catch (e) {
      if (sent) recording = null;
      if (!live || token !== sequence) return;
      busy = false;
      mode = 'home';
      const grantDraft = command === 'grant_local_search' ? draft : null;
      await refresh(error(e), true);
      if (grantDraft && live && mode === 'home') draft = grantDraft;
    }
  }
  async function refresh(message = '', move = false) {
    if (!panel.open || !live || busy || mode !== 'home') return;
    const token = ++sequence;
    try {
      const value = (await call('get_local_search_schedule', { goalId: goal.id })) as View;
      if (!live || !panel.open || token !== sequence || mode !== 'home') return;
      if (
        !value ||
        value.goalId !== goal.id ||
        !Array.isArray(value.attempts) ||
        !Array.isArray(value.findings) ||
        (value.grant &&
          (!isGoalId(value.grant.id) ||
            value.grant.goalId !== goal.id ||
            !(value.grant.status in statusLabel)))
      )
        throw Error();
      const was = doc.activeElement,
        focused = was instanceof HTMLElement && body.contains(was) ? was.dataset.scheduleAction : undefined;
      home(value);
      explain(message);
      if (focused)
        [...body.querySelectorAll<HTMLButtonElement>('button')]
          .find((x) => x.dataset.scheduleAction === focused)
          ?.focus();
      if (move && (doc.activeElement === doc.body || panel.contains(doc.activeElement))) focusFirst();
    } catch (e) {
      if (live && token === sequence) {
        body.replaceChildren(button('Read saved status', () => void refresh('', true)));
        explain(error(e));
      }
    }
  }
  function home(value: View) {
    body.replaceChildren();
    const grant = value.grant;
    if (!grant || grant.status === 'revoked') {
      body.append(
        el('p', grant ? 'The previous grant was revoked.' : 'No local search is authorized for this goal.'),
        button('Set up local search', edit),
      );
    }
    if (grant) {
      const capped = grant.used >= grant.attemptCap;
      body.append(
        el('h3', capped && grant.status !== 'revoked' ? 'Attempt cap reached' : statusLabel[grant.status]),
        el('p', source),
        el('p', 'Title words: ' + grant.terms),
        el(
          'p',
          interval(grant.intervalMinutes) +
            ' · ' +
            grant.used +
            ' of ' +
            grant.attemptCap +
            ' attempts used.',
        ),
      );
      if (grant.nextDue !== null && !capped && grant.status === 'enabled')
        body.append(el('p', 'Next check while open: ' + when(grant.nextDue)));
      if (grant.status !== 'revoked') {
        const selection = { goalId: goal.id, grantId: grant.id, revision: grant.revision };
        const change = (action: string, text: string) =>
          void perform('change_local_search_schedule', { selection, change: action }, text);
        if (!capped && grant.status !== 'paused')
          body.append(
            button(manualIntent ? 'Check previous attempt' : 'Check now', () => {
              manualIntent ??= crypto.randomUUID();
              void perform(
                'check_saved_listings',
                { input: { selection, requestId: manualIntent } },
                'Local check recorded.',
              );
            }),
          );
        if (!capped && (grant.status === 'granted' || grant.status === 'paused'))
          body.append(
            button(grant.status === 'paused' ? 'Resume recurring search' : 'Enable recurring search', () =>
              change('enable', 'Recurring local search enabled.'),
            ),
          );
        if (!capped && grant.status === 'enabled')
          body.append(button('Pause recurring search', () => change('pause', 'Recurring search paused.')));
        body.append(button('Revoke grant', () => change('revoke', 'Grant revoked.')));
      }
    }
    if (value.attempts.length) {
      body.append(el('h3', 'Recent checks'));
      const list = el('ul');
      for (const a of value.attempts) {
        const result =
          a.status === 'completed'
            ? a.newCount + ' new or changed matches'
            : a.status === 'source_unavailable'
              ? 'Could not read all local sources'
              : a.status === 'stopped'
                ? 'Stopped after grant changed'
                : 'Reserved · completion unconfirmed';
        list.append(
          el(
            'li',
            (a.trigger === 'scheduled' ? 'Scheduled' : 'Manual') +
              ' · ' +
              when(a.started) +
              ' · ' +
              result +
              ' · ' +
              a.terms,
          ),
        );
      }
      body.append(list);
    }
    if (value.findings.length) {
      body.append(el('h3', 'Saved matches'));
      const list = el('ul');
      for (const { listing, discoveredAt } of value.findings) {
        const row = el('li');
        row.append(
          el('strong', listing.title),
          el('p', listing.source),
          el('p', 'Source observed: ' + listing.observedAt + ' · Found locally: ' + when(discoveredAt)),
        );
        if (listing.originalUrl) row.append(el('p', listing.originalUrl));
        list.append(row);
      }
      body.append(list);
    }
    body.append(button('Read saved status', () => void refresh('Saved status updated.', true)));
  }
  function edit() {
    if (busy) return;
    dismissReview();
    mode = 'edit';
    ++sequence;
    explain('');
    const words = el('input');
    words.required = true;
    typed ??= { ...blank };
    words.value = typed.terms;
    const minutes = el('select');
    for (const m of [1, 15, 60, 1440]) {
      const opt = el('option', interval(m));
      opt.value = String(m);
      minutes.append(opt);
    }
    minutes.value = typed.minutes;
    const cap = el('input');
    cap.type = 'number';
    cap.min = '1';
    cap.max = '100';
    cap.value = typed.cap;
    const keep = () => { typed = { terms: words.value, minutes: minutes.value, cap: cap.value }; };
    for (const control of [words, minutes, cap]) control.addEventListener(control === minutes ? 'change' : 'input', keep);
    const review = button('Review local search', async () => {
      if (busy) return;
      keep();
      const terms = words.value.trim().split(/\s+/u).join(' '),
        count = cap.valueAsNumber;
      if (!terms || terms.split(' ').length > 12 || new TextEncoder().encode(terms).length > 200) {
        explain('Enter up to 12 title words.');
        words.focus();
        return;
      }
      if (!Number.isInteger(count) || count < 1 || count > 100) {
        explain('Enter an attempt cap between 1 and 100.');
        cap.focus();
        return;
      }
      const i = Number(minutes.value);
      if (!draft || draft.terms !== terms || draft.attemptCap !== count || draft.intervalMinutes !== i)
        draft = { terms, intervalMinutes: i, attemptCap: count, grantId: crypto.randomUUID() };
      const request = { ...draft, goalId: goal.id, scope };
      const token = ++sequence;
      busy = true;
      review.disabled = true;
      words.disabled = true;
      minutes.disabled = true;
      cap.disabled = true;
      try {
        const reply = (await call('prepare_local_search_grant', { input: request })) as Review;
        if (
          !reply ||
          !isGoalId(reply.reviewId) ||
          reply.goalTitle !== goal.title ||
          !reply.input ||
          reply.input.grantId !== request.grantId ||
          reply.input.goalId !== goal.id ||
          reply.input.scope !== scope ||
          reply.input.terms !== terms ||
          reply.input.intervalMinutes !== i ||
          reply.input.attemptCap !== count
        )
          throw 'stale_grant';
        const exact = { goalId: goal.id, grantId: request.grantId, reviewId: reply.reviewId };
        if (!live || token !== sequence || mode !== 'edit' || !panel.open) {
          void call('dismiss_local_search_grant', { input: exact }).catch(() => {});
          return;
        }
        reviewed = exact;
        busy = false;
        showReview(reply.input);
      } catch (e) {
        if (live && token === sequence && mode === 'edit') {
          busy = false;
          words.disabled = false;
          minutes.disabled = false;
          cap.disabled = false;
          review.disabled = false;
          explain(error(e));
          review.focus();
        }
      }
    });
    body.replaceChildren(
      el('p', source),
      label('All title words', words),
      label('Frequency', minutes),
      label('Total attempt cap', cap),
      review,
      button('Cancel', () => unsaved.requestLeave(() => {
        typed = null;
        ++sequence;
        busy = false;
        dismissReview();
        draft = null;
        mode = 'home';
        void refresh('', true);
      })),
    );
    words.focus();
  }
  function showReview(config: Draft) {
    mode = 'review';
    explain('');
    body.replaceChildren(
      el('h3', 'Review local search permission'),
      el('p', 'Goal: ' + goal.title),
      el('p', source),
      el('p', 'The title must contain all these words: ' + config.terms),
      el(
        'p',
        interval(config.intervalMinutes) + ' when enabled · Maximum ' + config.attemptCap + ' attempts.',
      ),
      el('p', limits),
      el(
        'p',
        'This permission covers local reading only. You must review personal claims yourself. Accounts, credentials and applications require separate authority.',
      ),
      button('Grant local search', () => {
        if (!reviewed || busy) return;
        const exact = reviewed;
        reviewed = null;
        void perform(
          'grant_local_search',
          { input: exact },
          'Grant recorded. Its current status is shown here.',
        );
      }),
      button('Edit settings', edit),
      button('Cancel', () => {
        if (busy) return;
        unsaved.requestLeave(() => {
          typed = null;
          dismissReview();
          draft = null;
          mode = 'home';
          void refresh('', true);
        });
      }),
    );
    focusFirst();
  }
  panel.addEventListener('toggle', () => {
    if (!live) return;
    dismissReview();
    ++sequence;
    busy = false;
    mode = 'home';
    draft = null;
    explain('');
    // Closing the section keeps what was typed, and opening it shows it again.
    if (!panel.open) body.replaceChildren();
    else if (hasEntries()) edit();
    else void refresh();
  });
  if ('__TAURI_INTERNALS__' in window)
    void listen<string>('local-search-completed', (e) => {
      if (e.payload === goal.id) void refresh();
    }, { target: { kind: 'WebviewWindow', label: 'main' } })
      .then((end) => {
        if (live) unlisten = end;
        else end();
      })
      .catch(() => {});
  return {
    dispose() {
      dismissReview();
      unsaved.dispose();
      live = false;
      ++sequence;
      unlisten?.();
      host.replaceChildren();
    },
  };
}
