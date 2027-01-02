import { newGoalId } from './local-goals';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import { holdTypedForm } from './unsaved-wording-departure';
import { revealWorkspaceControl } from './workspace-focus';
import { buttonLabels } from './application-ways';
import type { PacketOperation } from './campaign-document-packet';
import type { ApplicationFollowupAdapter, ApplicationSummary, Followup, FollowupChange, FollowupRequest, SentApplication, SentApplications } from './local-application-followup';
import './application-followup.css';

const delivery = {
  approved: 'Approved. Delivery has not been confirmed.',
  retryAvailable: 'No delivery was confirmed. A retry is available from the saved application review.',
  stopped: 'Stopped. No confirmed delivery.',
  unconfirmed: 'Delivery is unconfirmed.',
  sent: 'Sent. The destination confirmed this application.',
};
const sentBy: Record<SentApplication['listed'], string> = {
  goal_applications: 'Sent through Gmail after your review.',
  gmail_approvals: 'Sent through Gmail by an automatic approval.',
  form_page: 'Submitted with a browser form.',
};
// Kareero filled in such a form and did not submit it, so only the person's words are said.
const reportedForm = {
  submitted: 'Filled-in browser form. You reported that you submitted it yourself.',
  not_sure: 'Filled-in browser form. You reported that you are not sure whether you submitted it.',
  unreadable: 'Filled-in browser form. Kareero cannot read what you answered about it.',
};
const howSent = (item: SentApplication) =>
  item.listed === 'form_page' && item.reported ? reportedForm[item.reported] : sentBy[item.listed];
/** The screens which hold the records of Gmail and browser applications. */
export type SentApplicationRecords = {
  /** Open the goal which holds the record of a Gmail application. */
  open(record: SentApplication, opener: HTMLButtonElement): void;
  /** The browser form page of these saved documents, or null when they cannot be read. */
  readForm(packet: PacketOperation): Promise<null | ((host: HTMLElement, back: () => void) => { dispose(): void })>;
  /** Open the imported application history under Career documents. */
  openImportedHistory(opener: HTMLButtonElement): void;
};
const utc = new Intl.DateTimeFormat(undefined, {dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC'});
/** The fields of the two forms which differ from what is saved. */
type Typed = { kind?: string; note?: string; day?: string; step?: string };
type Pending = { request: FollowupRequest; typed: Typed; busy: boolean; retry: boolean };

export function createApplicationFollowup(api: ApplicationFollowupAdapter, makeId = newGoalId) {
  const pending = new Map<string, Pending>();
  let observing: { attemptId: string; refresh: () => void } | null = null;
  // The words of a refused save, until a form shows them again.
  const refused = new Map<string, Typed>();
  return function mount(host: HTMLElement, backToToday: () => void, workspace?: Pick<CvDraftWorkspace, 'holdLeave'>,
    records?: SentApplicationRecords) {
    const doc = host.ownerDocument;
    function make<K extends keyof HTMLElementTagNameMap>(tag: K, copy = '') {
      const node = doc.createElement(tag);
      if (copy) node.textContent = copy;
      return node;
    }
    const heading = make('h1', 'Applications');
    heading.tabIndex = -1;
    const status = make('p');
    status.setAttribute('role', 'status');
    const body = make('div');
    body.className = 'application-followup';
    host.replaceChildren(heading, status, body);
    heading.focus();
    // The open application's two forms, held here so that a redraw keeps them.
    let forms: { typed(): unknown; unsaved(): boolean; discard(): void } | null = null;
    const unsaved = holdTypedForm({
      host, panel: body, identity: 'application-followup', workspace,
      unsaved: () => !!forms?.unsaved(),
      typed: () => forms?.typed(),
      discarded: () => forms?.discard(),
      fallback: () => body.querySelector<HTMLElement>('textarea, button') ?? heading,
    });

    function button(copy: string, action: () => void) {
      const node = make('button', copy);
      node.type = 'button';
      node.className = 'button button-secondary';
      node.addEventListener('click', action);
      return node;
    }
    function actions(...nodes: HTMLElement[]) {
      const area = make('div');
      area.className = 'actions';
      area.append(...nodes);
      return area;
    }
    function time(value: string) {
      const label = value.length === 10 ? value : utc.format(new Date(value)) + ' UTC';
      const node = make('time', label);
      node.dateTime = value;
      return node;
    }
    function focusAfter(previous: Element | null, next: HTMLElement) {
      if (doc.activeElement === previous || (previous && !previous.isConnected && doc.activeElement === doc.body)) next.focus();
    }

    let generation = 0;
    let active = true;
    const current = (value: number) => active && generation === value;
    // Reveal once on entry. A later reply or a scroll through the document
    // must not pull the reader back to the control that still has focus.
    function revealEntry(event: FocusEvent) {
      const target = event.target;
      if (!(target instanceof HTMLElement) || doc.activeElement !== target || !doc.hasFocus() ||
          !active || !host.contains(body) || !body.contains(target)) return;
      const label = target.previousElementSibling;
      const row = target.closest<HTMLElement>('.application-list > li');
      const feedback = target.closest('.application-original-header')
        ?.parentElement?.querySelector<HTMLElement>(':scope > [role="status"]');
      revealWorkspaceControl(target, label instanceof HTMLLabelElement && label.control === target ? label : row ?? feedback);
    }
    body.addEventListener('focusin', revealEntry);
    let shown = 20, sentShown = 20;
    // The browser form page opened from a row, which stands in the place of the list.
    let formPage: { view: { dispose(): void }; place: HTMLElement } | null = null;
    function closeForm() {
      formPage?.view.dispose();
      formPage?.place.remove();
      formPage = null;
    }
    // Rows of automatic approvals have no identity of their own here, so their place stands for one.
    const sentKey = (item: SentApplication, index: number) => item.goalId + ':' + (item.listed === 'goal_applications'
      ? item.applicationId : item.listed === 'form_page' ? item.packet.packetVersionId : index);
    const lookFirst = 'look in the sent mail of your Gmail account and, for an application made in the browser, on the site of the employer.';
    const notInList = 'Your imported application history is not part of this list.';
    function importedHistory() {
      const nodes: HTMLElement[] = [make('p', notInList)];
      if (records) {
        const control = button('Open imported application history', () => records.openImportedHistory(control));
        nodes.push(actions(control));
      }
      return nodes;
    }
    /** The records which a list does not hold, in one short line each below it. */
    function leftOut(sent: SentApplications) {
      return [
        ...(sent.importedHistory ? importedHistory() : []),
        ...(sent.ownReports ? [make('p', 'Applications which you reported yourself are not part of this list.')] : []),
      ];
    }
    /** That nothing was recorded, said only of what was read, and what the list leaves out. */
    function emptyList(sent: SentApplications) {
      const area = make('section');
      area.append(make('p', 'Kareero has recorded no application sent by Gmail or in the browser.'));
      if (sent.importedHistory) area.append(...importedHistory());
      if (sent.ownReports) area.append(make('p', 'Applications which you reported yourself are not part of this list. To read a report, go back to Today, open its goal and choose Application history beside the listing.'));
      return area;
    }
    /** The rows of the Gmail and browser applications and what could not be read of them. */
    function sentSection(sent: SentApplications | null, returnTo: string | undefined, controls: Map<string, HTMLButtonElement>,
      redraw: (refocus?: string) => void, headed: boolean) {
      const area = make('section');
      if (headed) area.append(make('h2', 'Gmail and browser applications'));
      if (!sent) {
        area.append(make('p', 'Kareero could not read your Gmail and browser applications. Try reading them again. Before you apply to a job again, ' + lookFirst));
      } else {
        for (const goal of sent.unreadableGoals) {
          area.append(make('p', 'Kareero could not read the applications of ' + (goal === null ? 'one of your goals' : 'your goal “' + goal + '”')
            + ', so they are not shown here. Before you apply to one of its jobs again, ' + lookFirst));
        }
      }
      if (!sent || sent.unreadableGoals.length) {
        area.append(actions(button('Try reading applications again', () => void list(returnTo))));
      }
      if (!sent?.applications.length) return area;
      const rows = make('ul');
      rows.className = 'application-list';
      sent.applications.slice(0, sentShown).forEach((item, index) => {
        const row = make('li');
        const name = make('p', (item.role ?? 'Saved job') + ' · ' + (item.goalTitle || 'Saved goal'));
        name.id = 'sent-application-' + index;
        const state = make('p', howSent(item) + (item.confirmed ? ' Confirmed as sent.' : ' Not confirmed as sent.'));
        state.id = name.id + '-state';
        row.append(name, state);
        if (records) {
          const key = sentKey(item, index);
          const control = button(buttonLabels[item.listed], () => {
            if (item.listed === 'form_page') void openForm(item.packet, key);
            else records.open(item, control);
          });
          control.setAttribute('aria-describedby', name.id + ' ' + state.id);
          controls.set(key, control);
          row.append(control);
        }
        rows.append(row);
      });
      area.append(rows);
      if (sentShown < sent.applications.length) {
        area.append(actions(button('Show more Gmail and browser applications', () => {
          const first = sentShown;
          sentShown += 20;
          redraw(sentKey(sent.applications[first], first));
        })));
      }
      return area;
    }
    let openingForm = false;
    async function openForm(packet: PacketOperation, key: string) {
      if (openingForm || !records) return;
      openingForm = true;
      const owner = generation;
      status.textContent = 'Opening that browser form…';
      let mountForm: Awaited<ReturnType<SentApplicationRecords['readForm']>> = null;
      try { mountForm = await records.readForm(packet); }
      catch { /* Said below. */ }
      openingForm = false;
      if (!current(owner)) return;
      if (!mountForm) {
        status.textContent = 'Kareero could not open that browser form, because it could not read its saved documents. Try again.';
        return;
      }
      generation++;
      status.textContent = '';
      body.replaceChildren();
      const place = make('div');
      host.append(place);
      formPage = { place, view: mountForm(place, () => void list(key)) };
    }
    async function list(returnTo?: string) {
      const owner = ++generation;
      observing = null;
      forms = null;
      const previous = doc.activeElement;
      closeForm();
      heading.textContent = 'Applications';
      status.textContent = 'Reading applications on this device…';
      body.replaceChildren(actions(button('Back to Today', backToToday)));
      try {
        const {applications, reminders, sent, testPortalUnreadable} = await api.list();
        if (!current(owner)) return;
        status.textContent = reminders === null ? 'Reminders are unavailable.' : '';
        function renderPage(start: number, refocus?: string, shownMore = false) {
          const rows = make('ul');
          const controls = new Map<string, HTMLButtonElement>();
          rows.className = 'application-list';
          const withSent = !sent || sent.applications.length > 0 || sent.unreadableGoals.length > 0;
          const parts: HTMLElement[] = [];
          if (withSent) parts.push(sentSection(sent, returnTo, controls, key => renderPage(0, key, true), applications.length > 0));
          if (applications.length) {
            if (withSent) parts.push(make('h2', 'Test portal attempts'));
            parts.push(rows);
          } else if (!withSent) parts.push(emptyList(sent));
          if (testPortalUnreadable) {
            parts.push(make('p', 'Kareero could not read your test portal attempts, so they are not shown here. Try reading them again.'));
            // The list above offers the same button when it was not all read.
            if (sent && !sent.unreadableGoals.length) {
              parts.push(actions(button('Try reading applications again', () => void list(returnTo))));
            }
          }
          applications.slice(0, shown).forEach((attempt, index) => {
            const row = make('li');
            const control = button(attempt.role + ' · ' + (attempt.goalTitle || 'Saved goal') + ' · attempt ' + (index + 1),
              () => void open(attempt));
            controls.set(attempt.attemptId, control);
            row.append(control, make('p', delivery[attempt.state]));
            const reminder = reminders?.[attempt.attemptId];
            if (reminder) {
              const next = make('p', 'Next step · ' + reminder.nextStep + ' · ');
              next.append(time(reminder.dueOn));
              row.append(next);
            }
            rows.append(row);
          });
          const footer = actions(button('Back to Today', backToToday));
          const below = sent && (withSent || applications.length) ? leftOut(sent) : [];
          if (shown < applications.length) footer.prepend(button('Show earlier applications', () => {
            const first = shown;
            shown += 20;
            renderPage(first);
          }));
          body.replaceChildren(...parts, ...below, footer);
          const target = refocus ? controls.get(refocus) : start > 0 ? controls.get(applications[start]?.attemptId) : undefined;
          if (start > 0 || shownMore) target?.focus();
          else focusAfter(previous, target || heading);
        }
        renderPage(0, returnTo);
      } catch {
        if (!current(owner)) return;
        status.textContent = 'The application history is unavailable.';
        const retry = button('Try reading applications again', () => void list(returnTo));
        body.prepend(actions(retry));
        focusAfter(previous, retry);
      }
    }

    function originalApplication(attempt: ApplicationSummary, owner: number) {
      const area = make('div');
      const opener = button('View original application', openReview);
      area.append(opener);
      let reading: HTMLElement | null = null;

      function openReview() {
        if (!current(owner) || reading) return;
        const panel = make('section');
        panel.className = 'application-original';
        const title = make('h2', 'Original application');
        title.id = 'original-application-title';
        title.tabIndex = -1;
        panel.setAttribute('aria-labelledby', title.id);
        const feedback = make('p');
        feedback.setAttribute('role', 'status');
        const contents = make('div');
        // A reopened attempt can have the same IDs but a different reader.
        const ownsPanel = () => current(owner) && reading === panel;
        const close = button('Close original application', () => {
          if (!ownsPanel()) return;
          reading = null;
          area.replaceChildren(opener);
          opener.focus();
        });
        const header = make('div');
        header.className = 'application-original-header';
        header.append(title, close);
        panel.append(header, feedback, contents);
        reading = panel;
        area.replaceChildren(panel);
        void read();

        async function read() {
          feedback.textContent = 'Reading the approved application on this device…';
          title.focus();
          if (!ownsPanel()) return;
          try {
            const review = await api.readOriginal(attempt);
            if (!ownsPanel()) return;
            const approved = make('p', 'Approved ');
            approved.className = 'application-original-date';
            approved.append(time(attempt.approvedAt));
            if (review.versionNumber != null) approved.append(' · Version ' + review.versionNumber);
            const message = make('p', review.form.message || 'No message was included.');
            message.className = 'application-original-text';
            contents.append(approved, make('h3', 'Message'), message, make('h3', 'Document text'));
            for (const file of review.documents) {
              const details = make('details');
              details.append(make('summary', file.filename));
              if (!file.paragraphs.length) details.append(make('p', 'No text was recorded.'));
              for (const text of file.paragraphs) {
                const paragraph = make('p', text);
                paragraph.className = 'application-original-text';
                details.append(paragraph);
              }
              const digest = make('p', 'File SHA-256 ');
              digest.className = 'application-original-digest';
              digest.append(make('code', file.sha256));
              details.append(digest);
              contents.append(details);
            }
            feedback.textContent = 'Showing the text saved at approval.';
          } catch {
            if (!ownsPanel()) return;
            feedback.textContent = 'The approved application is unavailable.';
            const retry = button('Try reading the original again', () => {
              if (!ownsPanel() || !contents.contains(retry)) return;
              contents.replaceChildren();
              void read();
            });
            contents.replaceChildren(actions(retry));
          }
        }
      }
      return area;
    }

    async function open(attempt: ApplicationSummary) {
      const owner = ++generation;
      heading.textContent = attempt.role;
      heading.focus();
      status.textContent = 'Reading follow-up on this device…';
      const facts = make('dl');
      facts.className = 'application-evidence';
      function fact(key: string, value: string | HTMLElement) {
        const detail = make('dd');
        detail.append(value);
        facts.append(make('dt', key), detail);
      }
      fact('Delivery', delivery[attempt.state]);
      fact('Goal', attempt.goalTitle || 'Original saved goal · ' + attempt.goalId);
      fact('Source', attempt.source || 'Source reference unavailable');
      fact('Listing observed', time(attempt.observedAt));
      fact(attempt.receipt ? 'Submitted version' : 'Reviewed version', attempt.packetVersion);
      fact('Destination', attempt.destination);
      if (attempt.receipt) {
        fact('Receipt', attempt.receipt.receiptId);
        fact('Received', time(attempt.receipt.receivedAt));
      }
      const local = make('div');
      local.className = 'application-followup-local';
      body.replaceChildren(facts, originalApplication(attempt, owner), local, actions(button('Back to applications',
        () => unsaved.requestLeave(() => void list(attempt.attemptId)))));

      // Unset fields show what is saved. A save covers only the words it was made from.
      const draft: Typed = {};
      let saved: Followup | null = null;
      forms = {
        typed: () => draft,
        // Words of a refused save which no form has shown again go with the rest.
        discard: () => { refused.delete(attempt.attemptId); },
        unsaved() {
          const change = pending.get(attempt.attemptId)?.request.change;
          const note = draft.note?.trim() ? draft.note : null;
          const day = draft.day ?? saved?.reminder?.dueOn ?? '';
          const step = draft.step ?? saved?.reminder?.nextStep ?? '';
          const reminderChanged = day !== (saved?.reminder?.dueOn ?? '') || step !== (saved?.reminder?.nextStep ?? '');
          return note !== null && !(change?.kind === 'record_response' && change.note === note)
            || reminderChanged && !(change?.kind === 'set_reminder' && change.dueOn === day && change.nextStep === step);
        },
      };

      observing = {attemptId: attempt.attemptId, refresh: () => { if (current(owner)) void refresh(); }};
      // A start ends a save which was stopped while Kareero stayed open.
      let unread = false;
      async function refresh(message = '') {
        try {
          const snapshot = await api.read(attempt);
          unread = false;
          if (current(owner)) render(snapshot, message);
        } catch {
          if (!current(owner)) return;
          const previous = doc.activeElement;
          const hadFocus = local.contains(previous);
          status.textContent = 'Follow-up is unavailable. The original delivery evidence is shown above.'
            + (unread ? ' If it still cannot be read, close Kareero and open it again.' : '');
          unread = true;
          const retry = button('Try reading follow-up again', () => void refresh());
          local.replaceChildren(actions(retry));
          if (hadFocus) focusAfter(previous, retry);
        }
      }

      async function settle(snapshot: Followup, intent: Pending, checking: boolean) {
        if (intent.busy || !current(owner)) return;
        intent.busy = true;
        intent.retry = false;
        render(snapshot, checking ? 'Checking this save…' : 'Saving on this device…');
        try {
          const confirmed = checking ? await api.check(attempt, intent.request) : (await api.save(attempt, intent.request), true);
          intent.busy = false;
          if (confirmed) {
            pending.delete(attempt.attemptId);
            const change = intent.request.change;
            if (change.kind === 'record_response' && draft.note === change.note) { delete draft.note; delete draft.kind; }
            if (change.kind === 'set_reminder') {
              if (draft.day === change.dueOn) delete draft.day;
              if (draft.step === change.nextStep) delete draft.step;
            }
            if (current(owner)) await refresh('Saved on this device.');
          } else {
            intent.retry = true;
            if (current(owner)) render(snapshot, 'No receipt found yet. You can retry the same save.');
          }
        } catch (error) {
          intent.busy = false;
          if (error === 'reminder_changed' || error === 'operation_conflict' || error === 'invalid_input') {
            pending.delete(attempt.attemptId);
            refused.set(attempt.attemptId, intent.typed);
            if (current(owner)) await refresh(error === 'reminder_changed'
              ? 'The reminder changed in another view. Check the current next step before editing.'
              : 'Kareero could not save these changes. Review your follow-up and try again.');
          } else if (current(owner)) render(snapshot, 'Kareero could not confirm this save. Check the original operation.');
        } finally {
          if (!current(owner) && observing?.attemptId === attempt.attemptId) observing.refresh();
        }
      }

      function render(snapshot: Followup, message: string) {
        const previous = doc.activeElement;
        const hadFocus = local.contains(previous);
        saved = snapshot;
        const responses = make('section');
        responses.append(make('h2', 'Replies and interviews'));
        if (snapshot.responses.length) {
          const notes = make('ul');
          for (const response of snapshot.responses) {
            const row = make('li');
            const label = make('p', (response.response === 'reply' ? 'Reply' : 'Interview') + ' · ');
            label.append(time(response.recordedAt));
            row.append(label, make('p', response.note));
            notes.append(row);
          }
          responses.append(notes);
        } else responses.append(make('p', 'No replies or interviews recorded.'));
        const nextStep = make('section');
        nextStep.append(make('h2', 'Next step'));
        if (snapshot.reminder) {
          const next = make('p', snapshot.reminder.nextStep + ' · ');
          next.append(time(snapshot.reminder.dueOn));
          nextStep.append(next);
        } else nextStep.append(make('p', 'No reminder set.'));

        function submit(change: FollowupChange) {
          if (!current(owner) || pending.has(attempt.attemptId)) return;
          // A refused save puts back only these, so the rest shows what is saved by then.
          const typed: Typed = change.kind === 'record_response' ? {kind: change.response, note: change.note}
            : change.kind === 'set_reminder' ? {
              day: change.dueOn === snapshot.reminder?.dueOn ? undefined : change.dueOn,
              step: change.nextStep === snapshot.reminder?.nextStep ? undefined : change.nextStep,
            } : {};
          const intent = {request: {attemptId: attempt.attemptId, operationId: makeId(), change}, typed, busy: false, retry: false};
          pending.set(attempt.attemptId, intent);
          void settle(snapshot, intent, false);
        }
        const intent = pending.get(attempt.attemptId);
        let focus: HTMLElement = heading;
        local.replaceChildren(responses, nextStep);
        if (intent) {
          const change = intent.request.change;
          const text = change.kind === 'record_response' ? change.note
            : change.kind === 'set_reminder' ? change.nextStep + ' · ' + change.dueOn
            : 'Clearing the reminder';
          const summary = make('p', text);
          summary.className = 'pending-followup';
          const check = button('Check save', () => void settle(snapshot, intent, true));
          check.disabled = intent.busy;
          const options = actions(check);
          if (intent.retry) options.append(button('Retry the same save', () => void settle(snapshot, intent, false)));
          local.append(make('h3', 'Save awaiting confirmation'), summary, options);
          if (!check.disabled) focus = check;
          if (!message) message = intent.busy ? 'Saving on this device…' : 'This save still needs confirmation.';
        } else {
          const back = refused.get(attempt.attemptId);
          refused.delete(attempt.attemptId);
          if (back) {
            draft.note ??= back.note;
            draft.kind ??= back.kind;
            draft.day ??= back.day;
            draft.step ??= back.step;
          }
          const kind = make('select');
          kind.append(new Option('Reply', 'reply'), new Option('Interview', 'interview'));
          const note = make('textarea');
          note.required = true;
          note.maxLength = 2000;
          kind.value = draft.kind ?? 'reply';
          note.value = draft.note ?? '';
          kind.addEventListener('change', () => { draft.kind = kind.value; });
          note.addEventListener('input', () => { draft.note = note.value; });
          const form = make('form');
          function field(id: string, label: string, input: HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement) {
            const fieldLabel = make('label', label);
            fieldLabel.htmlFor = id;
            input.id = id;
            return [fieldLabel, input];
          }
          function save(label: string) {
            const control = make('button', label);
            control.type = 'submit';
            control.className = 'button button-primary';
            return control;
          }
          const saveResponse = save('Save response');
          form.append(...field('followup-response-kind', 'Response type', kind),
            ...field('followup-response-note', 'Response note', note), actions(saveResponse));
          form.addEventListener('submit', event => {
            event.preventDefault();
            if (!note.value.trim()) { note.focus(); return; }
            submit({kind: 'record_response', response: kind.value === 'interview' ? 'interview' : 'reply', note: note.value});
          });
          responses.append(form);
          const reminderForm = make('form');
          const day = make('input');
          day.type = 'date';
          day.required = true;
          day.value = draft.day ?? snapshot.reminder?.dueOn ?? '';
          day.addEventListener('input', () => {
            draft.day = day.value === (snapshot.reminder?.dueOn ?? '') ? undefined : day.value;
          });
          const step = make('input');
          step.required = true;
          step.maxLength = 240;
          step.value = draft.step ?? snapshot.reminder?.nextStep ?? '';
          step.addEventListener('input', () => {
            draft.step = step.value === (snapshot.reminder?.nextStep ?? '') ? undefined : step.value;
          });
          const saveReminder = save('Save reminder');
          const controls = actions(saveReminder);
          if (snapshot.reminder && snapshot.reminderRevision) {
            const expectedRevision = snapshot.reminderRevision;
            controls.append(button('Clear reminder', () => submit({kind: 'clear_reminder', expectedRevision})));
          }
          reminderForm.append(...field('followup-due-on', 'Reminder date', day), ...field('followup-next-step', 'Next step', step), controls);
          reminderForm.addEventListener('submit', event => {
            event.preventDefault();
            if (!step.value.trim()) { step.focus(); return; }
            submit({kind: 'set_reminder', dueOn: day.value, nextStep: step.value, expectedRevision: snapshot.reminderRevision});
          });
          nextStep.append(reminderForm);
          focus = saveResponse;
        }
        status.textContent = message;
        if (hadFocus) focusAfter(previous, focus);
      }
      await refresh();
    }
    void list();
    return {dispose() {
      closeForm();
      unsaved.dispose();
      active = false;
      generation++;
      observing = null;
      body.removeEventListener('focusin', revealEntry);
    }};
  };
}
