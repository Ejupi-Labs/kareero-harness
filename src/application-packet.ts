import { followPacketVisit } from './application-packet-visit';
import { enteredPacketRecovery } from './entered-packet-recovery';
import { manualPreparationEvidence } from './manual-preparation-evidence';
import { mountApplicationSend } from './application-send';
import {
  packetAdapter,
  isPacketOperation,
  type PacketApi,
  type PacketContext,
  type PacketDraft,
  type FactWording,
  type Operation,
  type Preview,
  type Saved,
  type Reviewed,
} from './local-packets';
import type { AssessmentScope, EvidenceSource } from './local-assessments';

let nextManualPacketLabel = 0;

export function mountApplicationPacket(
  host: HTMLElement,
  scope: AssessmentScope,
  back: () => void,
  api: PacketApi = packetAdapter(),
  useInSession?: (item: Saved) => void,
) {
  const doc = host.ownerDocument;
  let closeApplication: (() => void) | null = null;
  const key = 'application-packet-pending.' + scope.goalId + '.' + scope.vacancyId;
  let alive = true,
    busy = false,
    notice = '';
  let context: PacketContext,
    draft: PacketDraft,
    preview: Preview | null = null,
    saved: Saved | null = null,
    pending: Operation | null = null;
  let checkedAbsent = false;
  const recovery = scope.vacancyId.startsWith('manual:') ? enteredPacketRecovery(doc, scope, key) : null;
  let unreadable = false;
  let needsFreshReview = false;
  let visit: ReturnType<typeof followPacketVisit> | undefined;
  function open() {
    if (recovery) {
      const current = recovery.read();
      checkedAbsent = false;
      if (current === 'unreadable' || (current === null && pending)) {
        unreadable = true;
        notice = 'Kareero could not read the previous save for this listing. Try again before preparing a new version.';
        draw(true);
        return;
      }
      unreadable = false;
      pending = current;
      if (pending) {
        notice = 'Check the previous save to find out whether your documents were saved.';
        draw(true);
        return;
      }
    } else {
      try {
        const prior = JSON.parse(doc.defaultView?.localStorage.getItem(key) ?? 'null');
        if (isPacketOperation(prior, scope)) pending = prior;
      } catch {
        /* Storage may be unavailable in the webview. */
      }
    }
    load();
  }

  function stillCurrent(op: Operation) {
    if (!alive) return false;
    if (!recovery || recovery.matches(op)) return true;
    unreadable = true;
    checkedAbsent = false;
    notice = 'The saved request has changed or cannot be read. Read the save status again for this listing.';
    return false;
  }

  function remember(op: Operation | null) {
    pending = op;
    checkedAbsent = false;
    try {
      if (op) doc.defaultView?.localStorage.setItem(key, JSON.stringify(op));
      else doc.defaultView?.localStorage.removeItem(key);
    } catch {
      /* Native receipts and history remain available. */
    }
  }
  function el<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  }
  function button(label: string, run: () => void, primary = false) {
    const b = el('button', label);
    b.type = 'button';
    b.className = primary ? 'button button-primary' : 'button button-secondary';
    b.disabled = busy;
    b.onclick = run;
    return b;
  }
  const blank = (ctx: PacketContext): PacketDraft => ({
    selection: ctx.postings[0].selection,
    baseVersion: ctx.history[0]?.version ?? 0,
    name: '',
    contact: '',
    narrative: '',
    narrativeApproved: false,
    facts: [],
  });
  function question(text: string, input: HTMLInputElement | HTMLTextAreaElement, checkbox = false) {
    const caption = el('label', text);
    if (!scope.vacancyId.startsWith('manual:')) {
      if (checkbox) {
        caption.className = 'vacancy-check';
        caption.prepend(input);
      } else caption.append(input);
      return caption;
    }
    // Each manual question has one native label. Its enclosing focus context
    // includes the whole visible question as well as the control.
    input.id = 'manual-packet-control-' + ++nextManualPacketLabel;
    caption.htmlFor = input.id;
    const row = el('div');
    row.className = checkbox ? 'packet-question vacancy-check' : 'packet-question';
    row.dataset.focusContext = '';
    if (checkbox) row.append(input, caption);
    else row.append(caption, input);
    return row;
  }
  function field(label: string, value: string, set: (v: string) => void, max: number, multi = true) {
    const input = multi ? el('textarea') : el('input');
    input.value = value;
    input.maxLength = max;
    input.oninput = () => set(input.value);
    return question(label, input);
  }
  function tick(label: string, value: boolean, set: (b: boolean) => void) {
    const input = el('input');
    input.type = 'checkbox';
    input.checked = value;
    input.onchange = () => set(input.checked);
    return { l: question(label, input, true), input };
  }
  function source(s: EvidenceSource) {
    if (s.manualObservation) return manualPreparationEvidence(doc, s);
    const part = el('section');
    part.append(
      el('h3', s.listingTitle),
      el('p', s.goalTitle + ' · ' + s.provider + ' · observed ' + s.observedAt),
    );
    part.append(
      el(
        'p',
        s.source?.sourceUrl ?? s.browserObservation?.payload.source.originalUrl ?? 'Original URL unavailable',
      ),
      el('p', 'Recorded availability: ' + (s.source?.availability ?? s.referenceState)),
    );
    return part;
  }
  function exact(review: Reviewed) {
    const part = el('section');
    part.append(source(review.source));
    const details = el('details');
    details.append(el('summary', 'Evidence used in this version'));
    for (const f of review.facts)
      details.append(el('p', f.contribution + ' — ' + f.source + ' · confirmed ' + f.confirmedAt));
    part.append(details);
    for (const [name, paragraphs] of [
      ['CV', review.documents.cv],
      ['Cover letter', review.documents.letter],
    ] as const) {
      const section = el('section');
      section.append(el('h3', name));
      for (const p of paragraphs) section.append(el(p.style === 'body' ? 'p' : 'h4', p.text));
      part.append(section);
    }
    return part;
  }
  function correct(d: PacketDraft) {
    draft = structuredClone(d);
    const chosen = context.postings.find((p) => p.selection.revision === draft.selection.revision);
    if (!chosen) {
      draft.selection = context.postings[0].selection;
      notice = 'The listing changed. Review the current posting before saving a new version.';
    }
    const current = draft.facts.filter((p) =>
      context.facts.some((f) => f.id === p.id && f.revision === p.revision),
    );
    if (current.length !== draft.facts.length) {
      notice += ' A selected fact changed. Select its current version to use it.';
      draft.facts = current;
    }
    draft.baseVersion = context.history[0]?.version ?? 0;
    saved = null;
    preview = null;
  }
  function editor(panel: HTMLElement) {
    const manual = scope.vacancyId.startsWith('manual:');
    if (context.postings.length > 1) {
      const label = el('label', 'Original posting');
      const choices = el('select');
      for (const [i, p] of context.postings.entries()) {
        const opt = el(
          'option',
          p.source.source?.sourceName ?? p.source.source?.sourceUrl ?? 'Posting ' + (i + 1),
        );
        opt.value = String(i);
        opt.selected = p.selection.revision === draft.selection.revision;
        choices.append(opt);
      }
      choices.onchange = () => {
        draft.selection = context.postings[Number(choices.value)].selection;
        draw();
      };
      label.append(choices);
      panel.append(label);
    }
    const selected = context.postings.find((p) => p.selection.revision === draft.selection.revision);
    if (selected) panel.append(source(selected.source));
    const approve = tick('I approve this motivation for the letter', draft.narrativeApproved, (v) => {
      draft.narrativeApproved = v;
    });
    panel.append(
      field(
        'Name (optional)',
        draft.name,
        (v) => {
          draft.name = v;
        },
        150,
        false,
      ),
      field(
        'Contact details (optional)',
        draft.contact,
        (v) => {
          draft.contact = v;
        },
        600,
      ),
      field(
        'Why are you applying?',
        draft.narrative,
        (v) => {
          draft.narrative = v;
          draft.narrativeApproved = false;
          approve.input.checked = false;
        },
        2400,
      ),
      approve.l,
      el('h3', 'Confirmed career facts'),
    );
    if (!context.facts.length)
      panel.append(
        el(
          'p',
          'Which project or job supports this application? Add and confirm it in Career profile, then return to this listing.',
        ),
      );
    for (const f of context.facts) {
      const pick = draft.facts.find((p) => p.id === f.id);
      const chooser = tick('Include ' + f.contribution, !!pick, (on) => {
        if (manual && (!alive || busy || !host.contains(panel))) return;
        const current = manual ? draft.facts.find((p) => p.id === f.id) : pick;
        if (manual && on === !!current) return;
        if (on && !current)
          draft.facts.push({
            id: f.id,
            revision: f.revision,
            cv: f.contribution,
            letter: f.contribution,
            wordingApproved: false,
          });
        else if (!on) draft.facts = draft.facts.filter((p) => p.id !== f.id);
        if (manual) syncManualWordings();
        else {
          draw();
          panelFocus('fact-' + f.id);
        }
      });
      chooser.input.dataset.packetFocus = 'fact-' + f.id;
      panel.append(chooser.l, el('p', f.source + ' · confirmed ' + f.confirmedAt));
    }
    function wordingGroup(p: FactWording, index: number) {
      const f = context.facts.find((f) => f.id === p.id);
      if (!f) return null;
      const { contribution } = f;
      const group = el('fieldset');
      const legend = el('legend');
      group.append(legend);
      const approve = tick('I confirm my revised wording matches this fact', p.wordingApproved, (v) => {
        p.wordingApproved = v;
      });
      for (const [k, label] of [
        ['cv', 'CV wording'],
        ['letter', 'Cover letter wording'],
      ] as const) {
        group.append(
          field(
            label,
            p[k],
            (v) => {
              p[k] = v;
              p.wordingApproved = false;
              approve.input.checked = false;
            },
            2000,
          ),
        );
      }
      group.append(el('p', 'Leave either field empty to omit this fact from that document.'), approve.l);
      const move = button('Move fact earlier', () => {
        if (manual && (!alive || busy || !host.contains(panel))) return;
        const from = manual ? draft.facts.indexOf(p) : index;
        if (from < 1) return;
        [draft.facts[from - 1], draft.facts[from]] = [p, draft.facts[from - 1]];
        if (manual) {
          const focused = doc.activeElement === move;
          syncManualWordings();
          if (focused) (move.isConnected ? move : group.querySelector('textarea'))?.focus();
        } else draw();
      });
      function setPosition(position: number) {
        const text = String(position + 1) + '. ' + contribution;
        if (legend.textContent !== text) legend.textContent = text;
        if (position === 0) move.remove();
        else if (move.parentNode !== group) group.append(move);
      }
      setPosition(index);
      return { group, setPosition };
    }
    const review = button(
      'Review CV and cover letter',
      () =>
        action(async () => {
          const result = await api.preview(draft);
          if (!alive) return;
          if (result.questions.length) {
            notice = result.questions.join(' ');
          } else {
            preview = result;
            notice = '';
          }
        }),
      true,
    );
    const wordingGroups = new Map<FactWording, NonNullable<ReturnType<typeof wordingGroup>>>();
    function syncManualWordings() {
      for (const [fact, item] of wordingGroups) {
        if (draft.facts.includes(fact)) continue;
        item.group.remove();
        wordingGroups.delete(fact);
      }
      // Only remove, insert or move wording groups. The checkbox undergoing
      // native activation and the rest of the editor keep their DOM identity.
      let next: HTMLElement = review;
      for (let index = draft.facts.length - 1; index >= 0; index--) {
        const fact = draft.facts[index];
        let item = wordingGroups.get(fact);
        if (!item) {
          const created = wordingGroup(fact, index);
          if (!created) continue;
          item = created;
          wordingGroups.set(fact, item);
        } else item.setPosition(index);
        if (item.group.nextSibling !== next) panel.insertBefore(item.group, next);
        next = item.group;
      }
    }
    if (manual) {
      panel.append(review);
      syncManualWordings();
    } else {
      draft.facts.forEach((p, index) => {
        const item = wordingGroup(p, index);
        if (item) panel.append(item.group);
      });
      panel.append(review);
    }
  }
  function errorCode(e: unknown) {
    return typeof e === 'object' && e !== null && 'code' in e ? String(e.code) : '';
  }
  async function reloadDraft() {
    preview = null;
    notice = 'The reviewed version can no longer be saved. Check the latest listing and facts, then review again.';
    try {
      const current = await api.context(scope);
      if (!alive) return;
      context = current;
      if (draft) correct(draft);
      else draft = blank(current);
    } catch {
      notice = 'Current evidence could not be read. Return to this listing and try again.';
    }
  }
  async function action(work: () => Promise<void>, opening = false) {
    if (busy || !alive) return;
    busy = true;
    host.setAttribute('aria-busy', 'true');
    for (const b of host.querySelectorAll('button,input,textarea,select'))
      (b as HTMLButtonElement).disabled = true;
    // The disappearing launch button or a disabled submitter is not a new
    // destination. Track changes after this view has assumed focus.
    if (recovery) {
      if (opening && !context) draw(true);
      visit = followPacketVisit(host);
    }
    try {
      await work();
    } catch (e) {
      if (!alive) return;
      const code = errorCode(e);
      if (!recovery && ['stale_fact', 'stale_evidence', 'packet_conflict', 'packet_review_expired'].includes(code)) {
        remember(null);
        await reloadDraft();
      } else
        notice = pending
          ? 'Kareero could not confirm this save. Check the same save before starting another.'
          : 'Kareero could not complete this action. You can try again.';
    } finally {
      const restore = !visit || visit.current();
      visit?.stop();
      visit = undefined;
      if (alive) {
        busy = false;
        host.removeAttribute('aria-busy');
        draw(restore);
      }
    }
  }
  function accept(value: Saved) {
    const recovered = recovery && pending;
    if (recovered && !stillCurrent(recovered)) return;
    saved = value;
    preview = null;
    notice = '';
    if (!recovery) remember(null);
    else if (recovered) {
      const cleared = recovery.clear(recovered);
      pending = null;
      checkedAbsent = false;
      notice = 'Version ' + value.version + ' saved on this device.' +
        (cleared ? '' : ' The save status could not be cleared. Check it again before preparing another version.');
    }
    if (!context) return;
    const summary = {
      version: value.version,
      savedAt: value.savedAt,
      operationId: value.operation.operationId,
    };
    context.history = [summary, ...context.history.filter((v) => v.operationId !== summary.operationId)].sort(
      (a, b) => b.version - a.version,
    );
  }
  function save(op: Operation, retry = false) {
    return action(async () => {
      if (!recovery) remember(op);
      else {
        if (retry) {
          if (!checkedAbsent || !stillCurrent(op)) return;
        } else {
          const reservation = recovery.reserve(op);
          if (reservation === 'unavailable') {
            notice = 'Kareero could not store the recovery details. Your documents were not saved. Your review is still here.';
            return;
          }
          if (reservation !== 'ready') {
            pending = reservation;
            checkedAbsent = false;
            notice = 'Another save for this listing needs a check first. No new save was started.';
            return;
          }
        }
        pending = op;
        preview = null;
        checkedAbsent = false;
      }
      try {
        const done = await api.save(op);
        if (alive) accept(done);
      } catch (error) {
        if (!recovery) throw error;
        if (!stillCurrent(op)) return;
        const code = errorCode(error);
        // After a lost response an expired retry says nothing about an earlier
        // dispatch still in progress. Only a fresh, definite refusal can retire it.
        if (!retry && ['stale_fact', 'stale_evidence', 'packet_review_expired'].includes(code) && recovery.clear(op)) {
          pending = null;
          await reloadDraft();
        } else {
          notice = retry && code === 'packet_review_expired'
            ? 'The review expired. The earlier save may still finish. Check it again before making another version.'
            : 'Kareero could not confirm this save. Check the same save before starting another.';
        }
      }
    });
  }
  async function reopenAfterClosure() {
    if (!recovery) return;
    const result = 'Unfinished save closed. No new version was saved.';
    try {
      const current = await api.context(scope);
      if (!alive) return;
      if (recovery.read() !== null) {
        unreadable = true;
        notice = result + ' Read the current save status before continuing.';
        return;
      }
      context = current;
      needsFreshReview = false;
      notice = 'Review the documents again before saving.';
      if (draft) correct(draft);
      else draft = blank(current);
      notice = result + ' ' + notice;
    } catch {
      notice = result + ' The listing and facts could not be loaded. Try loading them again.';
    }
  }
  function closeUnfinished(op: Operation) {
    return action(async () => {
      if (!recovery || !checkedAbsent || !stillCurrent(op)) return;
      checkedAbsent = false;
      const winner = await api.closeUnfinished(op);
      if (!stillCurrent(op)) return;
      if (winner) {
        accept(winner);
        return;
      }
      if (!recovery.clear(op)) {
        notice = 'The unfinished save was closed. Check again to clear its recovery details.';
        return;
      }
      pending = null;
      preview = null;
      saved = null;
      needsFreshReview = true;
      await reopenAfterClosure();
    });
  }
  function panelFocus(key: string) {
    [...host.querySelectorAll<HTMLElement>('[data-packet-focus]')]
      .find((el) => el.dataset.packetFocus === key)
      ?.focus();
  }
  function draw(focus = false) {
    if (!alive) return;
    const panel = el('section');
    panel.className = 'packet-editor';
    const heading = el('h2', 'Application packet');
    heading.tabIndex = -1;
    panel.append(heading);
    const message = el('p', notice);
    message.setAttribute('role', 'status');
    panel.append(message);
    if ((unreadable || pending) && recovery) {
      const entry = api.enteredJob;
      if (entry && entry.listing.goalId === scope.goalId && 'manual:' + entry.listing.listingId === scope.vacancyId) {
        panel.append(el('h3', entry.listing.title));
        if (entry.goalTitle) panel.append(el('p', entry.goalTitle));
        panel.append(el('p', 'Entered manually · Listing ID ' + entry.listing.listingId));
      }
    }
    if (recovery && busy && !context && !pending) {
      message.textContent = 'Loading application packet…';
    } else if (!recovery && !context) {
      panel.append(button('Load packet', load));
    } else if (unreadable) {
      panel.append(button('Read save status again', open, true));
    } else if (pending) {
      panel.append(
        el('p', 'Checking a specific save keeps the same reviewed contents.'),
        button(
          'Check this save',
          () =>
            action(async () => {
              const op = pending!;
              if (recovery) checkedAbsent = false;
              if (!stillCurrent(op)) return;
              const done = await api.check(op);
              if (!stillCurrent(op)) return;
              if (done) accept(done);
              else {
                checkedAbsent = true;
                notice = 'No receipt was found for this save.';
              }
            }),
          true,
        ),
      );
      if (checkedAbsent) {
        const op = pending;
        panel.append(button('Retry the same save', () => void save(op, true)));
        if (recovery) {
          const explanation = el('p', 'If this version was already saved, Kareero will open it. Otherwise, closing stops this save and you’ll need to review the documents again. Earlier versions are kept.');
          explanation.id = 'unfinished-save-' + ++nextManualPacketLabel;
          const close = button('Close unfinished save', () => void closeUnfinished(op));
          close.setAttribute('aria-describedby', explanation.id);
          panel.append(explanation, close);
        }
      }
    } else if (saved) {
      panel.append(
        el('h3', 'Version ' + saved.version),
        el('p', 'Saved ' + saved.savedAt + ' · evidence reviewed ' + saved.reviewed.reviewedAt),
        exact(saved.reviewed),
      );
      panel.append(
        button(
          'Export Word documents',
          () =>
            action(async () => {
              const paths = await api.export(scope, saved!.operation.operationId);
              if (alive)
                notice = 'Files saved on this device. CV: ' + paths.cv + ' · Cover letter: ' + paths.letter;
            }),
          true,
        ),
        ...(scope.vacancyId.startsWith('manual:') ? [] : [
          useInSession ? button('Use this version in agent session', () => {
            if (saved && isPacketOperation(saved.operation, scope)) useInSession(saved);
          }) : button('Review application', () => {
            if (!saved) return;
            closeApplication = mountApplicationSend(host, {...scope,operationId:saved.operation.operationId}, () => {
              closeApplication?.();closeApplication=null;draw(true);
            });
          }),
        ]),
        button('Revise this version', () =>
          action(async () => {
            const current = await api.context(scope);
            if (!alive) return;
            context = current;
            notice = '';
            correct(saved!.reviewed.draft);
          }),
        ),
      );
    } else if (needsFreshReview) {
      panel.append(button('Load packet', () => void action(reopenAfterClosure)));
    } else if (!context) {
      panel.append(button('Load packet', load));
    } else if (preview?.operation) {
      const op = preview.operation;
      panel.append(
        el('h3', 'Review both documents'),
        exact(preview.reviewed),
        button(
          'Save reviewed version',
          () => {
            void save(op);
          },
          true,
        ),
        button('Return to editing', () => {
          preview = null;
          notice = '';
          draw(true);
        }),
      );
    } else editor(panel);
    if (context && !pending && !needsFreshReview && !unreadable && context.history.length) {
      const history = el('section');
      history.append(el('h3', 'Saved versions'));
      for (const item of context.history)
        history.append(
          button('Open version ' + item.version + ' · ' + item.savedAt, () =>
            action(async () => {
              const value = await api.get(scope, item.operationId);
              if (alive) accept(value);
            }),
          ),
        );
      panel.append(history);
    }
    panel.append(button('Back to listing', back));
    host.replaceChildren(panel);
    if (focus) heading.focus();
  }
  function load() {
    void action(async () => {
      const current = await api.context(scope);
      if (!alive) return;
      context = current;
      draft = blank(current);
      notice = '';
    }, true);
  }
  host.textContent = 'Loading packet…';
  open();
  return {
    dispose() {
      alive = false;
      visit?.stop();
      closeApplication?.();
    },
  };
}
