import { enteredPacketRecovery } from './entered-packet-recovery';
import { manualPreparationEvidence } from './manual-preparation-evidence';
import { mountApplicationSend } from './application-send';
import {
  packetAdapter,
  isPacketOperation,
  sameCapturedAttachments,
  type CapturedAttachments,
  type PacketApi,
  type PacketContext,
  type PacketDraft,
  type FactWording,
  type Operation,
  type Preview,
  type Saved,
  type Reviewed,
} from './local-packets';
import type { AssessmentScope, EvidenceSource, ManualEvidenceExpectation } from './local-assessments';
import {
  currentCapturedVersion,
  sameCapturedVersion,
  samePacketOrigin,
  selectedPacketVersion,
  validateCapturedContext,
  validateCapturedPacketRecord,
  validateCapturedPreview,
  validateCapturedVersion,
  validateRecoveredCapture,
  type CapturedPacketEntry,
} from './captured-packet';
import { followPacketVisit, updatePacketStatus } from './application-packet-visit';
import { focusWorkspaceControl, measureWorkspaceFocus, revealWorkspaceControl } from './workspace-focus';

export type ApplicationProfile = {
  factVisitState(): 'new' | 'resume' | 'review';
  openFact(place: HTMLElement, back: () => void): () => void;
};

let nextPacketLabel = 0;

// Both manual entry points must retain the linked observation across profile reads.
export function mountEnteredApplication(
  host: HTMLElement, scope: AssessmentScope, back: () => void,
  expected: ManualEvidenceExpectation, profile?: ApplicationProfile,
) {
  return mountApplicationPacket(host, scope, back, packetAdapter(undefined, expected),
    undefined, undefined, undefined, undefined, profile);
}

export function mountApplicationPacket(
  host: HTMLElement,
  scope: AssessmentScope,
  back: () => void,
  api: PacketApi = packetAdapter(),
  useInSession?: (item: Saved) => void,
  entry?: CapturedPacketEntry,
  continueToGmail?: (review: CapturedAttachments, stillHere?: () => boolean) => void,
  resume?: CapturedAttachments,
  profile?: ApplicationProfile,
) {
  const doc = host.ownerDocument;
  const captured = scope.vacancyId.startsWith('browser:');
  const key = 'application-packet-pending.' + scope.goalId + '.' + scope.vacancyId;
  let closeFact: (() => void) | null = null;
  let closeApplication: (() => void) | null = null;
  let visit: ReturnType<typeof followPacketVisit> | undefined;
  let quietFinish = false;
  let alive = true, busy = false, choosing = false, changed = false;
  let context: PacketContext, draft: PacketDraft;
  let preview: Preview | null = null, saved: Saved | null = null;
  let pending: Operation | null = null, checkedAbsent = false;
  let confirmedPendingCopy: Saved | null = null;
  let notice = '', storageWarning = '', marker: string | null = null;
  let confirmation: HTMLElement | null = null;
  let originalSelection: Saved | undefined;
  let cancelFeedback: (() => void) | undefined;
  let conflict: string | null = null;
  let attachmentReview: CapturedAttachments | null = null;
  const reviewedAttachments = new Map<string, CapturedAttachments>();
  let continuationSequence = 0;
  let attachmentEffect = false;
  let refreshAttachmentActions: (() => void) | undefined;
  let closeAttachmentActions: (() => void) | undefined;
  let returning = captured && resume ? structuredClone(resume) : undefined;
  let returnedVersion: Saved | undefined;

  function leaveListing() {
    if (manual) retire();
    else continuationSequence++;
    closeAttachmentActions?.();
    back();
  }

  function warnPersistence() {
    storageWarning = 'This device could not keep the save reference. Check the saved versions before starting again.';
  }
  const manual = scope.vacancyId.startsWith('manual:');
  const localListing = captured || manual;
  const recovery = localListing ? enteredPacketRecovery(doc, scope, key) : null;
  let unreadable = false;
  let needsFreshReview = false;
  const closedNotice = 'Unfinished save closed. No new version was saved.';

  function here() {
    return alive && (!manual || host.isConnected);
  }

  function outsideFocus() {
    const active = doc.activeElement;
    return !!active && active !== doc.body && active !== doc.documentElement && !host.contains(active);
  }

  function readingPacket() {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed) return false;
    for (let i = 0; i < selection.rangeCount; i++) {
      if (selection.getRangeAt(i).intersectsNode(host)) return true;
    }
    return false;
  }

  function open() {
    if (confirmedPendingCopy && pending) {
      // Keep this visit tied to the operation whose receipt it confirmed.
      if (stillCurrent(pending)) {
        unreadable = false;
        notice = '';
      }
      draw(true);
      return;
    }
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
      if (current && ((pending && !recovery.matches(pending)) ||
          (preview?.operation && (current.operationId !== preview.operation.operationId ||
            current.digest !== preview.operation.digest)))) {
        preview = null;
        conflict = null;
      }
      pending = current;
      if (!current && preview) {
        notice = 'No previous save is waiting. Your review is still here.';
        draw(true);
        return;
      }
      if (pending) {
        notice = 'Check the previous save to find out whether your documents were saved.';
        draw(true);
        return;
      }
      if (manual && needsFreshReview) {
        draw(true);
        void reloadAfterClosure();
        return;
      }
    } else {
      try {
        marker = doc.defaultView?.localStorage.getItem(key) ?? null;
        const prior: unknown = JSON.parse(marker ?? 'null');
        if (isPacketOperation(prior, scope)) pending = prior;
        else if (marker) warnPersistence();
      } catch {
        warnPersistence();
      }
    }
    // Opening a local packet hides its launch button. Move focus before
    // observing the visit so a delayed blur cannot discard the first load.
    draw(localListing);
    load();
  }

  function stillCurrent(op: Operation) {
    if (!here()) return false;
    if (!recovery || recovery.matches(op)) return true;
    unreadable = true;
    checkedAbsent = false;
    notice = 'The saved request has changed or cannot be read. Read the save status again for this listing.';
    return false;
  }

  function remember(op: Operation | null) {
    // A previous visit must never erase the marker of another pending save.
    if (recovery) {
      if (op || !pending || !recovery.clear(pending)) return false;
      pending = null;
      checkedAbsent = false;
      conflict = null;
      return true;
    }
    try {
      const storage = doc.defaultView?.localStorage;
      if (storage && storage.getItem(key) !== marker) return false;
      if (op) storage?.setItem(key, JSON.stringify(op));
      else storage?.removeItem(key);
      marker = op ? JSON.stringify(op) : null;
      storageWarning = '';
    } catch {
      warnPersistence();
    }
    if (op?.operationId !== conflict) conflict = null;
    pending = op;
    checkedAbsent = false;
    return true;
  }
  function statusText() {
    const confirmed = !unreadable && confirmedPendingCopy
      ? 'Version ' + confirmedPendingCopy.version + ' was saved on this device. Kareero could not clear its recovery record. ' +
        'Use Check this save to try clearing it again.'
      : '';
    return [confirmed, notice, storageWarning].filter(Boolean).join(' ');
  }

  function announce(text: string) {
    notice = text;
    const status = host.querySelector<HTMLElement>('.packet-editor > [role=status]');
    cancelFeedback?.();
    if (status) cancelFeedback = updatePacketStatus(status, statusText());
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
    b.onclick = () => {
      if (!closeFact && !b.disabled && here() && host.contains(b) &&
        !b.closest('[hidden], [inert]') && (!busy || run === leaveListing)) run();
    };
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
    if (!localListing) {
      if (checkbox) {
        caption.className = 'vacancy-check';
        caption.prepend(input);
      } else caption.append(input);
      return caption;
    }
    // Keep the sole native label separate from the live control. The enclosing
    // focus context still includes both the caption and the answer.
    input.id = 'application-packet-control-' + ++nextPacketLabel;
    caption.htmlFor = input.id;
    const row = el('div');
    row.className = checkbox ? 'packet-question vacancy-check' : 'packet-question';
    row.dataset.focusContext = '';
    if (checkbox) row.append(input, caption);
    else row.append(caption, input);
    return row;
  }
  function ownsQuestion(control: HTMLElement) {
    return !localListing || (!closeFact && here() && host.isConnected && host.contains(control));
  }
  function field(label: string, value: string, set: (v: string) => void, max: number, multi = true) {
    const input = multi ? el('textarea') : el('input');
    input.value = value;
    input.maxLength = max;
    input.oninput = () => { if (ownsQuestion(input)) { edited(); set(input.value); } };
    return question(label, input);
  }
  function tick(label: string, value: boolean, set: (b: boolean) => void) {
    const input = el('input');
    input.type = 'checkbox';
    input.checked = value;
    input.onchange = () => { if (ownsQuestion(input)) { edited(); set(input.checked); } };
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
  function factEvidence(review: Reviewed) {
    const details = el('details');
    details.append(el('summary', 'Evidence used in this version'));
    for (const f of review.facts)
      details.append(el('p', f.contribution + ' — ' + f.source + ' · confirmed ' + f.confirmedAt));
    return details;
  }
  function documentText(section: HTMLElement, paragraphs: Reviewed['documents']['cv']) {
    for (const p of paragraphs) section.append(el(p.style === 'body' ? 'p' : 'h4', p.text));
  }
  function exact(review: Reviewed) {
    const part = el('section');
    if (!captured) part.append(source(review.source));
    part.append(factEvidence(review));
    for (const [name, paragraphs] of [
      ['CV', review.documents.cv],
      ['Cover letter', review.documents.letter],
    ] as const) {
      const section = el('section');
      section.append(el('h3', name));
      documentText(section, paragraphs);
      part.append(section);
    }
    return part;
  }
  function correct(d: PacketDraft) {
    choosing = false;
    changed = true;
    draft = structuredClone(d);
    const chosen = context.postings.find((p) => p.selection.revision === draft.selection.revision);
    if (!chosen) {
      draft.selection = context.postings[0].selection;
      notice += captured
        ? ' The goal title changed. Review the current goal before saving.'
        : ' The listing changed. Review the current posting before saving a new version.';
    }
    const current = draft.facts.filter((p) =>
      context.facts.some((f) => f.id === p.id && f.revision === p.revision),
    );
    if (current.length !== draft.facts.length) {
      notice += ' A selected fact changed or is no longer available. Select its current version and confirm the wording to use it.';
      draft.facts = current;
    }
    draft.baseVersion = context.history[0]?.version ?? 0;
    attachmentReview = null;
    saved = null;
    preview = null;
  }
  // The workspace reveals a focused control with its enclosing question
  // or saved group. Finish that same movement before watching a new read.
  function focusInContext(control: HTMLElement) {
    focusWorkspaceControl(control, control.closest<HTMLElement>('[data-focus-context]'));
  }
  function offerFirstFact(
    panel: HTMLElement, experience: HTMLElement, choices: HTMLElement,
    evidence: EvidenceSource, profile: ApplicationProfile, showFacts: () => void,
  ) {
    const prompt = el('div');
    prompt.className = 'application-first-fact';
    prompt.dataset.focusContext = '';
    const title = el('h3', 'What experience supports this application?');
    const guidance = el('p');
    const guidanceText = doc.createTextNode('');
    guidance.append(guidanceText);
    const status = el('p', 'No confirmed career facts yet.');
    status.setAttribute('role', 'status');
    const launch = el('span');
    const retry = button('Check career facts again', refresh);
    retry.onkeydown = preventRepeatedEnter;
    retry.hidden = true;
    const profileSlot = el('div');
    profileSlot.setAttribute('role', 'group');
    profileSlot.setAttribute('aria-label', 'Career profile editor');
    profileSlot.hidden = true;
    prompt.append(title, guidance, status, launch, retry, profileSlot);
    experience.append(prompt);
    let add: HTMLButtonElement | undefined;
    let launchState: ReturnType<ApplicationProfile['factVisitState']> | undefined;
    let checkBeforeNew = false;

    function preventRepeatedEnter(event: KeyboardEvent) {
      if (event.key === 'Enter' && event.repeat) event.preventDefault();
    }

    function report(text: string) {
      if (!here() || !host.contains(prompt)) return;
      cancelFeedback?.();
      if (status.textContent !== text) cancelFeedback = updatePacketStatus(status, text);
    }

    function showLaunch(): HTMLButtonElement {
      const state = profile.factVisitState();
      if (state === 'new' && checkBeforeNew) {
        retireLaunch();
        guidanceText.data = 'Check your confirmed career facts before starting another project.';
        retry.hidden = false;
        return retry;
      }
      const hint = state === 'review'
        ? 'Check the existing confirmation before starting another fact. Your answers are still here.'
        : state === 'resume'
          ? 'Your unfinished fact is kept while this app is open. Finish it before choosing whether to include it.'
          : 'Both documents need a confirmed project or job. Add one to your profile, then choose whether to include it.';
      if (guidanceText.data !== hint) guidanceText.data = hint;
      if (state === launchState && add && add.parentElement === launch) return add;
      const next = button(state === 'review' ? 'Review fact save' : state === 'resume' ? 'Resume career fact' : 'Add a career fact', () => {
        // A confirmation can finish while the person is answering the application.
        // Never turn a request to resume or check into a blank new project.
        if (next !== add) return;
        const current = profile.factVisitState();
        if (current !== state) {
          const ownFocus = doc.activeElement === next;
          checkBeforeNew = current === 'new';
          const replacement = showLaunch();
          if (ownFocus && replacement !== next) focusInContext(replacement);
          refresh();
        } else if (recovery?.read() !== null) refresh();
        else openProfile();
      });
      next.onkeydown = preventRepeatedEnter;
      launchState = state;
      add = next;
      launch.replaceChildren(next);
      return next;
    }
    showLaunch();

    function retireLaunch() {
      add?.remove();
      add = undefined;
      launchState = undefined;
    }

    function refresh() {
      if (!here() || busy || !host.contains(prompt)) return;
      const before = context;
      const original = draft;
      const selection = original.selection;
      const stateAtRead = profile.factVisitState();
      const pendingText = 'This application has a save to check. Your answers are still here. Resolve the save before continuing.';
      retry.hidden = false;
      if (recovery?.read() !== null) {
        report(pendingText);
        return;
      }
      void action('facts', loadContext, current => {
        if (!host.isConnected || !host.contains(prompt) || context !== before || draft !== original ||
            draft.selection !== selection) return;
        if (recovery?.read() !== null) {
          report(pendingText);
          return;
        }
        if (!samePacketOrigin(before, current) || (current.history[0]?.version ?? 0) !== original.baseVersion) {
          report('The job or its saved versions changed. Your answers are still here. Check the listing before continuing.');
          return;
        }
        if (!current.facts.length) {
          const state = profile.factVisitState();
          const previous = add;
          const ownedFocus = previous === doc.activeElement;
          checkBeforeNew = stateAtRead !== state && state === 'new';
          const next = showLaunch();
          report(state === 'resume'
            ? 'Your answers are here. Resume your unfinished fact when you are ready.'
            : state === 'review'
              ? 'Your answers are here. Review the existing save or check career facts again.'
              : 'No confirmed facts yet. If you just saved one, check again before adding another. Your answers are still here.');
          // Back already focused the appropriate live action. A read may
          // change its identity, but an unchanged action needs no new focus.
          if (ownedFocus && previous !== next) focusInContext(next);
          return;
        }
        // Only the confirmed facts may change. Never rebase the draft here.
        context = { ...before, facts: current.facts };
        retireLaunch();
        retry.remove();
        guidanceText.data = 'Choose which confirmed career facts support your documents.';
        showFacts();
        report('Your answers are here. Choose which confirmed facts to include.');
        const first = choices.querySelector<HTMLInputElement>('[data-packet-focus^="fact-"]');
        if (first) focusInContext(first);
      }, false, report);
    }

    function openProfile() {
      if (closeFact || !host.isConnected || !host.contains(prompt)) return;
      const step = el('section');
      step.className = 'application-fact-visit';
      const origin = el('p', evidence.goalTitle + ' · ' + evidence.listingTitle);
      const place = el('div');
      const notice = el('p', 'Your application stays open. Confirming a fact saves it to Career profile only.');
      step.append(origin, notice, place);
      retireLaunch();
      retry.hidden = true;
      profileSlot.append(step);
      profileSlot.hidden = false;
      guidanceText.data = 'A confirmed project or job will be available to choose for these documents.';
      // The form stays mounted. Only resume controls that were enabled before this visit.
      const suspended = [...panel.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLButtonElement | HTMLSelectElement>(
        'input:enabled, textarea:enabled, button:enabled, select:enabled',
      )];
      const listing = panel.querySelector('.packet-listing details:not([inert])');
      listing?.setAttribute('inert', '');
      const resume = suspended.map(control => {
        control.disabled = true;
        const value = control.value;
        const checked = control instanceof HTMLInputElement && control.checked;
        return () => {
          if (control.value !== value) control.value = value;
          if (control instanceof HTMLInputElement && control.type === 'checkbox') control.checked = checked;
          control.disabled = false;
        };
      });
      function restore() {
        listing?.removeAttribute('inert');
        for (const enable of resume) enable();
        retry.hidden = false;
        focusInContext(showLaunch());
      }
      let endVisit: (() => void) | undefined;
      try {
        const close = profile.openFact(place, () => {
          if (!here() || !host.isConnected || !host.contains(step) || !endVisit || closeFact !== endVisit) return;
          // A blank editor still has its draft until unmount. If no draft or
          // confirmation remains before Back, check the actual packet facts
          // before offering another new project.
          checkBeforeNew = profile.factVisitState() === 'new';
          endVisit();
          closeFact = null;
          restore();
          refresh();
        });
        endVisit = () => {
          close();
          step.remove();
          profileSlot.hidden = true;
        };
        closeFact = endVisit;
        report('Career profile open.');
      } catch {
        step.remove();
        profileSlot.hidden = true;
        restore();
        report('Career profile could not open. Your answers are still here.');
      }
    }
  }

  function editor(panel: HTMLElement) {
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
        if (!ownsQuestion(choices)) return;
        const posting = context.postings[Number(choices.value)];
        if (!posting || (localListing && posting.selection.revision === draft.selection.revision)) return;
        edited();
        draft.selection = posting.selection;
        draw();
      };
      label.append(choices);
      panel.append(label);
    }
    const selected = context.postings.find((p) => p.selection.revision === draft.selection.revision);
    if (selected && !captured) panel.append(source(selected.source));
    const canAdd = localListing && !context.facts.length && !!selected && !!profile;
    const experience = canAdd ? el('section') : panel;
    const choices = el('div');
    if (canAdd) {
      experience.setAttribute('aria-label', 'Application experience and answers');
      panel.append(experience);
      offerFirstFact(panel, experience, choices, selected.source, profile, () => showFacts(choices));
    }
    const approve = tick('I approve this motivation for the letter', draft.narrativeApproved, (v) => {
      draft.narrativeApproved = v;
    });
    experience.append(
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
    );
    if (canAdd) experience.append(choices);
    function showFacts(place?: HTMLElement) {
      const available = doc.createDocumentFragment();
      available.append(el('h3', 'Confirmed career facts'));
      if (!context.facts.length)
        available.append(el('p', 'Which project or job supports this application? Add and confirm it in Career profile, then return to this listing.'));
      for (const f of context.facts) {
        const pick = draft.facts.find((p) => p.id === f.id);
        const chooser = tick('Include ' + f.contribution, !!pick, (on) => {
          // A live checkbox has already changed before its change event.
          // Keep the draft in sync. The active read observes this edit too.
          if (localListing && (!alive || !host.contains(panel))) return;
          const current = localListing ? draft.facts.find((p) => p.id === f.id) : pick;
          if (localListing && on === !!current) return;
          if (on && !current)
            draft.facts.push({
              id: f.id,
              revision: f.revision,
              cv: f.contribution,
              letter: f.contribution,
              wordingApproved: false,
            });
          else if (!on) draft.facts = draft.facts.filter((p) => p.id !== f.id);
          if (localListing) syncWordings();
          else {
            draw();
            panelFocus('fact-' + f.id);
          }
        });
        chooser.input.dataset.packetFocus = 'fact-' + f.id;
        available.append(chooser.l, el('p', f.source + ' · confirmed ' + f.confirmedAt));
      }
      if (place) place.append(available);
      else panel.insertBefore(available, review.parentNode === panel ? review : null);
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
        if (localListing && (!alive || busy || !host.contains(panel))) return;
        const from = localListing ? draft.facts.indexOf(p) : index;
        if (from < 1) return;
        edited();
        [draft.facts[from - 1], draft.facts[from]] = [p, draft.facts[from - 1]];
        if (localListing) {
          const focused = doc.activeElement === move;
          syncWordings();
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
    const review = button('Review CV and cover letter', () => {
      const input = structuredClone(draft);
      void action('review', () => api.preview(input), result => {
        if (captured) validateCapturedPreview(context, result);
        if (result.questions.length) {
          announce(result.questions.join(' '));
          return;
        }
        preview = result;
        notice = '';
        draw(true);
      });
    }, true);
    if (!canAdd) showFacts();
    const wordingGroups = new Map<FactWording, NonNullable<ReturnType<typeof wordingGroup>>>();
    function syncWordings() {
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
    if (localListing) {
      panel.append(review);
      syncWordings();
    } else {
      draft.facts.forEach((p, index) => {
        const item = wordingGroup(p, index);
        if (item) panel.append(item.group);
      });
      panel.append(review);
    }
  }
  function edited() {
    changed = true;
    confirmation?.remove();
    confirmation = null;
  }
  const progress = {
    load: 'Loading the listing and saved versions…',
    open: 'Opening the saved CV and letter…',
    revise: 'Checking the latest listing and career facts…',
    facts: 'Checking confirmed career facts for this application…',
    review: 'Preparing both documents for review…',
    save: 'Saving the reviewed CV and letter…',
    check: 'Checking this save…',
    close: 'Closing the unfinished save…',
    reload: closedNotice + ' Loading the current listing and saved versions…',
    export: 'Exporting the Word documents…',
    attachments: 'Checking the two Word attachments…',
  };
  async function action<T>(
    kind: keyof typeof progress,
    read: () => Promise<T>,
    finish: (value: T) => void,
    retry = false,
    report = announce,
  ) {
    if (busy || !here()) return;
    busy = true;
    host.setAttribute('aria-busy', 'true');
    report(progress[kind]);
    visit = followPacketVisit(host);
    const manualRead = manual && (kind === 'load' || kind === 'check' || kind === 'close' || kind === 'reload');
    function mayFinish() {
      // An entered job can finish independently of focus elsewhere in the
      // workspace. Preserve a new interaction or selected text in this panel.
      if (manualRead && outsideFocus()) {
        if (readingPacket()) return false;
        quietFinish = true;
        return true;
      }
      return visit!.current();
    }
    try {
      const result = await read();
      if (!here()) return;
      if (kind !== 'export' && !mayFinish()) {
        report(confirmedPendingCopy ? 'Your place was kept. You can check the receipt again.' :
          pending ? 'Check this save to confirm the result.' : kind === 'reload'
            ? closedNotice + ' Your place was kept. Load the packet again to continue.'
            : 'Your place was kept. Choose the action again to continue.');
        return;
      }
      finish(result);
    } catch (error) {
      if (!here()) return;
      const code = typeof error === 'object' && error && 'code' in error ? String(error.code) : '';
      const refused = ['stale_fact', 'stale_evidence', 'packet_review_expired'].includes(code);
      if (pending && recovery && (kind === 'save' || kind === 'check' || kind === 'close') && !stillCurrent(pending)) {
        if (!manualRead || mayFinish()) draw(true);
        else announce(notice);
        return;
      }
      if (kind === 'save' && code === 'packet_conflict' && pending && captured) conflict = pending.operationId;
      if (kind === 'save' && !retry && (refused || (!recovery && !captured && code === 'packet_conflict')) &&
          visit.current() && remember(null)) {
        const retained = preview?.reviewed.draft;
        preview = null;
        choosing = !retained && !!context?.history.length;
        notice = 'The reviewed version can no longer be saved. Check the current listing and facts, then review again.';
        if (retained) correct(retained);
        draw(true);
        if (retained) offerRefresh();
      } else if (kind === 'save' && retry && code === 'packet_review_expired') {
        announce('The review expired. The earlier save may still finish. Check it again before making another version.');
      } else if (kind === 'reload') {
        if (recovery?.read() !== null) unreadable = true;
        const message = closedNotice + (unreadable
          ? ' Read the current save status before continuing.'
          : ' The listing and facts could not be loaded. Load the packet again or go back.');
        if (unreadable && mayFinish()) {
          notice = message;
          draw(true);
        } else announce(message);
      } else if (confirmedPendingCopy && kind === 'check') {
        report('Kareero could not verify the receipt again.');
      } else if (pending && kind !== 'load' && !(confirmedPendingCopy && kind === 'export')) {
        report('Kareero could not confirm this save. Check the same save before starting another.');
      } else if (kind === 'load') {
        announce('The listing or saved versions could not be verified. Load the packet again or go back.');
      } else if (kind === 'facts') {
        report('Kareero could not verify the listing and facts. Your answers are still here. Check again.');
      } else if (kind === 'open' || kind === 'revise') {
        announce('Kareero could not verify this version. Your work is still here. Try again or go back.');
      } else if (kind === 'attachments') {
        announce(visit.current()
          ? 'Kareero could not confirm these Word attachments. Check the listing and facts, or try the review again.'
          : 'Your place was kept. Choose the action again to continue.');
      } else if (kind === 'review' && refused && visit.current()) {
        announce('The listing or a fact changed. Refresh the evidence and check your wording before reviewing again.');
        offerRefresh();
      } else {
        announce(kind === 'export'
          ? 'Kareero could not confirm the export. Check your files before trying again.'
          : 'Kareero could not complete this action. You can try again.');
      }
    } finally {
      quietFinish = false;
      if (alive) {
        visit?.stop();
        visit = undefined;
        busy = false;
        host.removeAttribute('aria-busy');
      }
    }
  }
  function offerRefresh() {
    const panel = host.querySelector<HTMLElement>('.packet-editor');
    if (!panel || panel.querySelector('.refresh-packet')) return;
    const refresh = button('Refresh listing and facts', () => revise(draft));
    refresh.classList.add('refresh-packet');
    panel.querySelector('[role=status]')?.after(refresh);
  }
  function loadContext() {
    return api.context(scope).then(current => {
      if (captured) validateCapturedContext(scope, current, entry, context);
      return current;
    });
  }
  function checkRecoveredContext(value: Saved) {
    if (!captured || context || pending || saved !== value || !recovery) return;
    function slotAvailable() {
      if (recovery?.read() === null) return true;
      announce('Another save is waiting or its status is unavailable. You can still export this recovered copy.');
      return false;
    }
    if (!slotAvailable()) return;
    void action('revise', loadContext, current => {
      if (saved !== value || pending || !host.isConnected || !slotAvailable()) return;
      const row = current.history.find(item => item.operationId === value.operation.operationId &&
        item.version === value.version && item.savedAt === value.savedAt);
      if (!row) {
        announce('This saved version could not be matched to the latest history. You can still export the recovered copy.');
        return;
      }
      validateCapturedVersion(current, value, { row });
      context = current;
      notice = currentCapturedVersion(current, value) ? 'This version matches the current listing and career facts.' : '';
      draw(true);
    });
  }
  function revise(words: PacketDraft) {
    const original = captured ? saved : null;
    void action('revise', loadContext, current => {
      if (original) {
        const row = current.history.find(item => item.operationId === original.operation.operationId);
        if (!row) {
          announce('This saved version is missing from the latest history. You can still export the recovered copy.');
          return;
        }
        validateCapturedVersion(current, original, { row });
      }
      context = current;
      notice = '';
      correct(words);
      draw(true);
    });
  }
  function showVersion(value: Saved, message = '', handback = false) {
    attachmentReview = null;
    returnedVersion = handback ? value : undefined;
    saved = value;
    if (entry?.origin === 'agent' && value.operation.operationId === entry.packet?.operationId)
      originalSelection = value;
    choosing = changed = false;
    needsFreshReview = false;
    preview = null;
    notice = message;
    if (handback && currentCapturedVersion(context, value)) {
      draw();
      panelFocus('review-attachments', true);
    } else draw(true);
  }
  function reviewWordAttachments(value: Saved) {
    if (!captured || pending || saved !== value || !currentCapturedVersion(context, value)) return;
    void action('attachments', () => api.attachments(value), result => {
      if (saved !== value || !sameCapturedVersion(value, result.packet)) throw new Error('packet_response_unavailable');
      const previous = reviewedAttachments.get(value.operation.operationId);
      if (previous && !sameCapturedAttachments(previous, result)) throw new Error('packet_response_unavailable');
      reviewedAttachments.set(value.operation.operationId, result);
      attachmentReview = result;
      notice = '';
      draw(true);
    });
  }
  function accept(value: Saved, operation: Operation) {
    if (manual && pending !== operation) return;
    if (!stillCurrent(operation)) {
      draw(true);
      return;
    }
    if (captured) {
      if (context) validateCapturedVersion(context, value, { operation, preview });
      else validateRecoveredCapture(scope, entry, operation, value);
    }
    if (confirmedPendingCopy && !sameCapturedVersion(confirmedPendingCopy, value)) {
      announce('The new receipt disagrees with the confirmed version.');
      return;
    }
    if (!remember(null)) {
      if (manual) {
        // Keep the receipt even if the record is temporarily unreadable.
        // Rendering and export still require the live matching record.
        confirmedPendingCopy ??= value;
        preview = null;
        if (stillCurrent(operation)) notice = '';
        draw(true);
      } else announce('Another save needs checking. Return to this listing to check it.');
      return;
    }
    confirmedPendingCopy = null;
    if (context) {
      const row = { version: value.version, savedAt: value.savedAt, operationId: value.operation.operationId };
      const history = [row, ...context.history.filter(v => v.operationId !== row.operationId)]
        .sort((a, b) => b.version - a.version);
      context = { ...context, history };
    }
    showVersion(value, 'Version ' + value.version + ' saved on this device.');
  }
  function save(op: Operation, retry = false) {
    if (recovery) {
      if (retry) {
        if (!checkedAbsent || pending !== op || !stillCurrent(op)) {
          draw(true);
          return;
        }
      } else {
        const reservation = recovery.reserve(op);
        if (reservation === 'unavailable') {
          const message = 'Kareero could not store the recovery details. Your documents were not saved. Your review is still here.';
          if (captured) {
            unreadable = true;
            notice = message;
            draw(true);
          } else announce(message);
          return;
        }
        if (reservation !== 'ready') {
          if (captured) unreadable = true;
          else {
            pending = reservation;
            preview = null;
          }
          checkedAbsent = false;
          notice = 'Another save for this listing needs a check first. No new save was started.';
          draw(true);
          return;
        }
      }
      pending = op;
      checkedAbsent = false;
    } else if (!remember(op)) {
      announce('Another save needs checking. Return to this listing to check it.');
      return;
    }
    draw(true);
    void action('save', () => api.save(op), value => accept(value, op), retry);
  }
  function check(op: Operation) {
    checkedAbsent = false;
    host.querySelector('.retry-packet')?.remove();
    if (!stillCurrent(op)) {
      draw(true);
      return;
    }
    void action('check', () => api.check(op), value => {
      if (!stillCurrent(op)) {
        draw(true);
        return;
      }
      if (value) accept(value, op);
      else if (confirmedPendingCopy) {
        announce('The check did not find the previously confirmed receipt.');
      } else if (captured && context?.history.some(row => row.operationId === op.operationId)) {
        announce('Saved history and the receipt disagree. Check this save again before continuing.');
      } else {
        checkedAbsent = true;
        notice = 'No receipt was found for this save.';
        draw(true);
      }
    });
  }

  async function reloadAfterClosure() {
    if (!manual || !recovery || !here() || !needsFreshReview || pending) return;
    function slotAvailable() {
      if (recovery?.read() === null) return true;
      unreadable = true;
      notice = closedNotice + ' Read the current save status before continuing.';
      return false;
    }
    if (!slotAvailable()) {
      draw(!outsideFocus());
      return;
    }
    await action('reload', loadContext, current => {
      if (!slotAvailable()) {
        draw(true);
        return;
      }
      context = current;
      needsFreshReview = false;
      notice = closedNotice + ' Review the documents again before saving.';
      if (draft) correct(draft);
      else draft = blank(current);
      draw(true);
    });
  }

  async function closeUnfinished(op: Operation) {
    if (!manual || !recovery || !checkedAbsent || pending !== op) return;
    checkedAbsent = false;
    host.querySelector('.retry-packet')?.remove();
    if (!stillCurrent(op)) {
      draw(true);
      return;
    }
    // Both decisions are withdrawn before dispatch. The busy pending view
    // retains its own Check and Back while the native writer resolves closure.
    draw(true);
    let closed = false;
    await action('close', () => api.closeUnfinished(op), winner => {
      if (!stillCurrent(op)) {
        draw(true);
        return;
      }
      if (winner) {
        accept(winner, op);
        return;
      }
      if (!remember(null)) {
        announce('The unfinished save was closed. Check again to clear its recovery details.');
        return;
      }
      preview = saved = null;
      needsFreshReview = true;
      notice = closedNotice;
      closed = true;
      draw(true);
    });
    if (closed && here()) await reloadAfterClosure();
  }
  function recoverReview(operation: Operation, retained: Preview) {
    if (!checkedAbsent || conflict !== operation.operationId || retained.operation?.operationId !== conflict) return;
    void action('revise', loadContext, current => {
      const words = retained.reviewed.draft;
      const next = current.history.find(row => row.version === words.baseVersion + 1);
      if (!next || current.history.some(row => row.operationId === operation.operationId) || !remember(null)) {
        announce('A different save could not be verified. Check the original save again.');
        return;
      }
      context = current;
      notice = 'Another version was saved first. Check your wording against the latest version before saving.';
      correct(words);
      draw(true);
    });
  }
  function panelFocus(key: string, reveal = false) {
    const control = [...host.querySelectorAll<HTMLElement>('[data-packet-focus]')]
      .find(el => el.dataset.packetFocus === key);
    if (!control) return;
    if (reveal) focusInContext(control);
    else control.focus();
  }
  function protectDraft(from: HTMLButtonElement, choice: string, run: () => void) {
    confirmation?.remove();
    if (!changed) {
      run();
      return;
    }
    const group = el('div');
    group.className = 'packet-confirm';
    const close = () => {
      group.remove();
      confirmation = null;
      from.focus();
    };
    const keep = button('Keep editing', close);
    group.append(
      el('p', 'Your edits have not been saved. Changing versions will discard them.'),
      keep,
      button('Discard edits and ' + choice, () => { close(); run(); }),
    );
    from.after(group);
    confirmation = group;
    keep.focus();
  }
  function historyPanel() {
    const history = el('section');
    history.className = 'packet-history';
    history.append(el('h3', 'Saved versions'));
    const selected = captured ? selectedPacketVersion(context, entry, originalSelection) : null;
    if (entry?.origin === 'agent' && entry.packet && selected === null)
      history.append(el('p', 'The version selected in this session could not be confirmed.'));
    const versions = el('ol');
    if (!context.history.length) history.append(el('p', 'No saved versions were found for this listing.'));
    for (const [index, item] of context.history.entries()) {
      const row = el('li');
      const open = button(
        captured ? 'Open saved version ' + item.version : 'Open version ' + item.version + ' · ' + item.savedAt,
        () => protectDraft(open, 'open version ' + item.version, () => {
          void action('open', () => api.get(scope, item.operationId), value => {
            if (!value) {
              announce('This version could not be found. Try again or choose another saved version.');
              return;
            }
            if (captured) validateCapturedVersion(context, value, { row: item });
            showVersion(value);
          });
        }),
        choosing && index === 0,
      );
      row.append(open);
      if (captured) {
        const date = el('time', item.savedAt);
        date.dateTime = item.savedAt;
        const caption = el('span', index === 0 ? 'Latest · ' : 'Saved · ');
        caption.append(date);
        if (item.version === selected) caption.append(el('strong', 'Selected in Agent · Version ' + selected));
        row.append(caption);
      }
      versions.append(row);
    }
    history.append(versions);
    if (captured) {
      const start = button('Start a new version', () => protectDraft(start, 'start a new version', () => {
        void action('revise', loadContext, current => {
          context = current;
          draft = blank(context);
          choosing = changed = false;
          attachmentReview = null;
          preview = saved = null;
          notice = 'Starting a new version. Your saved versions stay available.';
          draw(true);
        });
      }));
      history.append(start);
    }
    return history;
  }
  function pendingCapture() {
    const part = el('header');
    part.className = 'packet-listing';
    const original = entry?.origin === 'goal' ? entry.listing.payload : undefined;
    const vacancy = entry?.origin === 'agent' ? entry.vacancy : undefined;
    const title = original?.title ?? vacancy?.title;
    const observed = original?.observedAt ?? vacancy?.observedAt;
    part.append(el('p', (entry?.goalTitle ?? scope.goalId) + ' · Browser'));
    if (title) part.append(el('h3', title));
    if (observed) part.append(el('p', 'Captured ' + observed));
    part.append(el('p', 'Receipt ' + scope.vacancyId.split(':')[1]));
    if (original) {
      const details = el('details');
      details.append(el('summary', 'Original listing'), el('p', original.source.originalUrl));
      part.append(details);
    }
    return part;
  }
  function listing(evidence: EvidenceSource) {
    const capture = evidence.browserObservation!;
    const part = el('header');
    part.className = 'packet-listing';
    const time = el('time', evidence.observedAt);
    time.dateTime = evidence.observedAt;
    const employer = capture.payload.employer;
    const byline = el('p', (employer ? employer + ' · ' : '') + 'Captured ');
    byline.append(time);
    const receipt = el('p', 'Receipt ');
    receipt.append(el('span', capture.commitReceiptId));
    const details = el('details');
    details.append(el('summary', 'Original listing'), el('p', capture.payload.source.originalUrl));
    if (capture.payload.excerpt) details.append(el('p', capture.payload.excerpt));
    part.append(el('p', evidence.goalTitle + ' · Browser'), el('h3', evidence.listingTitle), byline, receipt, details);
    return part;
  }
  function confirmedCopyView(panel: HTMLElement, value: Saved, operation: Operation) {
    panel.append(
      el('h3', 'Version ' + value.version),
      el('p', 'Saved ' + value.savedAt + ' · evidence reviewed ' + value.reviewed.reviewedAt),
      exact(value.reviewed),
      button('Check this save', () => check(operation), true),
      button('Export Word documents', () => {
        if (confirmedPendingCopy !== value || pending !== operation) return;
        if (!stillCurrent(operation)) {
          draw(true);
          return;
        }
        void action('export', () => api.export(scope, value.operation.operationId), paths => {
          announce('Files saved on this device. CV: ' + paths.cv + ' · Cover letter: ' + paths.letter);
        });
      }),
    );
  }

  function savedView(panel: HTMLElement, value: Saved) {
    const current = !manual && (!captured || (!!context && currentCapturedVersion(context, value)));
    const version = 'Version ' + value.version;
    const label = !context ? 'Recovered copy' : value.version === context.history[0]?.version ? 'Latest saved' : 'Earlier copy';
    panel.append(
      el('h3', captured ? 'CV and letter · ' + version + ' · ' + label : version),
      el('p', 'Saved ' + value.savedAt + ' · evidence reviewed ' + value.reviewed.reviewedAt),
    );
    if (captured && !context) {
      panel.append(el('p', 'This is the copy you saved. Check the latest listing and career facts before revising it.'));
    } else if (captured && !current) {
      const old = value.reviewed.source.goalTitle;
      if (old !== context.postings[0].source.goalTitle)
        panel.append(el('p', 'Previous goal title · ' + old));
      panel.append(el('p', value.version < context.history[0].version
        ? 'A newer version is available. You can export this copy or revise it as a new version.'
        : 'The listing or selected facts have changed. Revise this version before using it again.'));
    }
    let review: HTMLButtonElement | undefined;
    if (captured && current) {
      review = button('Review Word attachments', () => reviewWordAttachments(value), returnedVersion === value);
      review.dataset.packetFocus = 'review-attachments';
    }
    if (returnedVersion === value) {
      const handback = el('div');
      handback.dataset.focusContext = '';
      handback.append(el('p', 'Returned to saved ' + version + '.'));
      if (review) {
        // A held activation from the mail step must never open the pair.
        review.onkeydown = event => {
          if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
        };
        handback.append(review);
      }
      panel.append(handback);
    }
    panel.append(exact(value.reviewed));
    if (captured && !context) panel.append(button('Check listing and facts', () => checkRecoveredContext(value), true));
    const reviseButton = button('Revise this version', () => revise(value.reviewed.draft), captured && !!context);
    if (captured) panel.append(reviseButton);
    if (review && returnedVersion !== value) panel.append(review);
    const exportVersion = button('Export Word documents', () => {
      if (attachmentEffect) return;
      void action('export', () => api.export(scope, value.operation.operationId), paths => {
        announce('Files saved on this device. CV: ' + paths.cv + ' · Cover letter: ' + paths.letter);
      });
    }, !captured);
    panel.append(exportVersion);
    if (attachmentEffect) {
      // Back ends that review, but cannot undo an accepted native write.
      // Keep this separate action and any later keyboard focus in place.
      exportVersion.setAttribute('aria-disabled', 'true');
      refreshAttachmentActions = () => {
        if (!attachmentEffect && host.contains(exportVersion)) exportVersion.removeAttribute('aria-disabled');
      };
      closeAttachmentActions = () => {
        closeAttachmentActions = undefined;
        refreshAttachmentActions = undefined;
      };
    }
    if (current) panel.append(useInSession
      ? button('Use this version in agent session', () => {
          if (isPacketOperation(value.operation, scope)) useInSession(value);
        })
      : button(captured ? 'Review application at test portal' : 'Review application', () => {
          closeApplication = mountApplicationSend(host, { ...scope, operationId: value.operation.operationId }, () => {
            closeApplication?.();
            closeApplication = null;
            draw(true);
          });
        }));
    if (!captured) panel.append(reviseButton);
  }
  function attachmentsView(panel: HTMLElement, review: CapturedAttachments) {
    const value = review.packet;
    panel.append(
      el('h3', 'CV and letter · Version ' + value.version + ' · Latest saved'),
      el('p', 'Saved ' + value.savedAt + ' · evidence reviewed ' + value.reviewed.reviewedAt),
      el('p', 'Saved operation · ' + value.operation.operationId),
      el('p', 'These files are generated from saved wording. Their page layout has not been inspected. A previously exported copy may differ.'),
      factEvidence(value.reviewed),
    );
    for (const [index, attachment] of review.attachments.entries()) {
      const section = el('section');
      section.className = 'packet-attachment';
      const digest = el('details');
      const hash = el('p', attachment.sha256);
      hash.className = 'packet-attachment-digest';
      digest.append(el('summary', 'SHA-256'), hash);
      section.append(el('h3', attachment.name), el('p', attachment.bytes.toLocaleString() + ' bytes'), digest);
      documentText(section, index === 0 ? value.reviewed.documents.cv : value.reviewed.documents.letter);
      panel.append(section);
    }
    const actions = el('div');
    actions.className = 'packet-word-copy-actions';
    const local = el('div');
    local.className = 'packet-word-copy-local';
    const decisions = el('div');
    decisions.className = 'actions';
    const receipt = el('section');
    receipt.className = 'packet-word-copy-receipt';
    receipt.setAttribute('aria-label', 'Word file save result');
    const explanation = el('p', 'Saving creates a new local copy in Kareero’s application data. Nothing is sent.');
    explanation.id = 'packet-word-copy-explanation-' + ++nextPacketLabel;
    const outcome = el('p');
    outcome.setAttribute('role', 'status');
    outcome.setAttribute('aria-atomic', 'true');
    outcome.dataset.focusIdentity = '';
    const location = el('div');
    location.className = 'packet-attachment-location';
    const folderLabel = el('h3');
    const folderCaption = el('label', 'Folder path for this visit');
    folderLabel.append(folderCaption);
    folderLabel.id = 'packet-word-copy-folder-' + nextPacketLabel;
    location.setAttribute('role', 'group');
    location.setAttribute('aria-labelledby', folderLabel.id);
    const instructions = el('p',
      'Copy this path or select it by hand, then paste it into your file manager’s location field.');
    instructions.id = 'packet-word-copy-instructions-' + nextPacketLabel;
    const folderText = el('textarea');
    folderText.id = 'packet-word-copy-path-' + nextPacketLabel;
    folderCaption.htmlFor = folderText.id;
    folderText.dir = 'auto';
    folderText.rows = 2;
    folderText.readOnly = true;
    folderText.spellcheck = false;
    folderText.setAttribute('aria-labelledby', folderLabel.id);
    folderText.setAttribute('aria-describedby', instructions.id);
    const copyOutcome = el('p');
    copyOutcome.setAttribute('role', 'status');
    copyOutcome.setAttribute('aria-atomic', 'true');
    location.append(folderLabel, folderText, instructions, copyOutcome);
    let folder: string | null = null;
    let state: 'ready' | 'reading' | 'writing' | 'saved' | 'held' = 'ready';
    let clearStatus: (() => void) | undefined;
    let clearCopyStatus: (() => void) | undefined;
    let closeOperation: (() => void) | undefined;
    let closed = false;
    const mounted = () => !closed && alive && host.isConnected && host.contains(actions) &&
      !doc.hidden && !actions.closest('[hidden], [inert], [aria-hidden="true"]') &&
      attachmentReview === review && !!saved && !pending &&
      sameCapturedVersion(saved, value) && currentCapturedVersion(context, saved);
    const report = (message: string) => {
      clearStatus?.();
      clearStatus = updatePacketStatus(outcome, message);
    };
    const reportCopy = (message: string) => {
      clearCopyStatus?.();
      clearCopyStatus = updatePacketStatus(copyOutcome, message);
    };
    const sync = () => {
      saveCopy.setAttribute('aria-disabled', String(state !== 'ready' || attachmentEffect));
      copy.setAttribute('aria-disabled', String(!folder || attachmentEffect));
      next?.setAttribute('aria-disabled', String(attachmentEffect || state === 'reading'));
    };

    // It is possible to detach and reattach this same DOM before a reply.
    // Remember the departure even when the nodes are connected again.
    function protectVisit(reading?: ReturnType<typeof followPacketVisit>) {
      let departed = false;
      const hidden = () => { if (doc.hidden) departed = true; };
      const inspect = (records: MutationRecord[]) => {
        for (const record of records) {
          if (record.type === 'attributes' && (record.target as Element).contains(actions) ||
              Array.from(record.removedNodes).some(node => node.contains(actions))) departed = true;
        }
      };
      const observer = new MutationObserver(inspect);
      observer.observe(doc.documentElement, {
        subtree: true, childList: true, attributes: true, attributeFilter: ['hidden', 'inert', 'aria-hidden'],
      });
      doc.addEventListener('visibilitychange', hidden);
      const release = () => {
        observer.disconnect();
        doc.removeEventListener('visibilitychange', hidden);
        reading?.stop();
        if (closeOperation === release) closeOperation = undefined;
      };
      closeOperation = release;
      return {
        owns() { inspect(observer.takeRecords()); return !departed && mounted(); },
        release,
      };
    }

    async function saveFiles() {
      if (!mounted() || state !== 'ready' || attachmentEffect) return;
      const sequence = ++continuationSequence;
      const original = structuredClone(review);
      const reading = followPacketVisit(host);
      const owner = protectVisit(reading);
      const view = doc.defaultView;
      const left = view?.scrollX, top = view?.scrollY;
      state = 'reading';
      sync();
      report('Checking the two reviewed Word files…');
      let invoked = false;
      try {
        const fresh = await api.attachments(original.packet);
        if (!owner.owns() || continuationSequence !== sequence) return;
        if (!sameCapturedAttachments(original, fresh) || attachmentEffect) {
          state = 'held';
          report('The reviewed Word files changed or could not be verified. Go back to the saved version and review them again.');
          return;
        }
        invoked = attachmentEffect = true;
        state = 'writing';
        sync();
        report('Saving the two Word files on this device…');
        const result = await api.exportAttachments(original);
        if (!owner.owns() || continuationSequence !== sequence) return;
        const unselected = doc.getSelection()?.isCollapsed !== false;
        const stillOnSave = doc.activeElement === saveCopy;
        const revealResult = stillOnSave && unselected && doc.hasFocus() && reading.current() &&
          view?.scrollX === left && view?.scrollY === top;
        const keepLaterFocus = !stillOnSave && unselected ? measureWorkspaceFocus(panel) : undefined;
        folder = result;
        state = 'saved';
        folderText.defaultValue = folder;
        receipt.append(copy, location);
        saveCopy.textContent = 'Word files saved';
        report('Saved CV.docx and Cover letter.docx in a new local folder.');
        if (revealResult) revealWorkspaceControl(saveCopy, receipt);
        else keepLaterFocus?.();
      } catch {
        if (!owner.owns() || continuationSequence !== sequence) return;
        state = 'held';
        report(invoked
          ? 'Kareero could not confirm the export. The files may already exist. Check the saved version again before exporting another copy.'
          : 'The reviewed Word files changed or could not be verified. Go back to the saved version and review them again.');
      } finally {
        owner.release();
        if (state === 'reading' || state === 'writing') {
          state = 'held';
          if (!closed && alive && attachmentReview === review && host.contains(actions)) report(invoked
            ? 'The files may already exist. Check the saved version again before exporting another copy.'
            : 'The review changed before saving. Go back to the saved version and review the files again.');
        }
        if (invoked) attachmentEffect = false;
        refreshAttachmentActions?.();
      }
    }

    async function copyFolder() {
      if (!mounted() || !folder || attachmentEffect) return;
      const owner = protectVisit();
      const path = folder;
      const sequence = ++continuationSequence;
      attachmentEffect = true;
      sync();
      try {
        const clipboard = doc.defaultView?.navigator.clipboard;
        if (!clipboard?.writeText) throw new Error();
        await clipboard.writeText(path);
        if (owner.owns() && sequence === continuationSequence) reportCopy('Folder path copied.');
      } catch {
        if (owner.owns() && sequence === continuationSequence)
          reportCopy('Kareero could not copy the path. Select and copy the path by hand.');
      } finally {
        owner.release();
        attachmentEffect = false;
        refreshAttachmentActions?.();
      }
    }

    const saveCopy = button('Save both Word files', () => void saveFiles());
    saveCopy.setAttribute('aria-describedby', explanation.id);
    const copy = button('Copy folder path', () => void copyFolder());
    saveCopy.addEventListener('focus', () => {
      if (state === 'saved' && doc.getSelection()?.isCollapsed !== false)
        revealWorkspaceControl(saveCopy, receipt);
    });
    copy.addEventListener('focus', () => {
      if (doc.getSelection()?.isCollapsed !== false) revealWorkspaceControl(copy, outcome);
    });
    folderText.addEventListener('focus', () => {
      if (doc.getSelection()?.isCollapsed !== false) revealWorkspaceControl(folderText, folderLabel);
    });
    receipt.append(saveCopy, outcome);
    local.append(explanation, receipt);
    actions.append(local, decisions);
    const next = continueToGmail && button('Continue to Gmail in Agent', () => {
      if (attachmentEffect || state === 'reading') return;
      const sequence = ++continuationSequence;
      const stillHere = () => mounted() && !attachmentEffect && continuationSequence === sequence;
      if (stillHere()) continueToGmail(structuredClone(review), stillHere);
    }, true);
    if (next) {
      next.dataset.packetFocus = 'continue-to-gmail';
      decisions.append(next);
    }
    decisions.append(button('Back to saved version', () => {
      continuationSequence++;
      attachmentReview = null;
      notice = '';
      draw();
      panelFocus('review-attachments', returnedVersion === value);
    }));
    actions.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    });
    actions.addEventListener('click', event => {
      if (event.detail > 1 && (event.target === saveCopy || event.target === copy)) event.stopPropagation();
    }, true);
    closeAttachmentActions = () => {
      closed = true;
      closeOperation?.();
      clearStatus?.();
      clearCopyStatus?.();
      refreshAttachmentActions = undefined;
      closeAttachmentActions = undefined;
    };
    refreshAttachmentActions = sync;
    sync();
    panel.append(actions);
  }
  function draw(focus = false) {
    if (!here()) return;
    cancelFeedback?.();
    closeAttachmentActions?.();
    confirmation = null;
    const panel = el('section');
    panel.className = captured ? 'packet-editor captured-packet' : 'packet-editor';
    const heading = el('h2', attachmentReview ? 'Review Word attachments' : 'Application packet');
    heading.tabIndex = -1;
    panel.append(heading);
    if (captured) {
      const evidence = context?.postings[0]?.source ?? saved?.reviewed.source;
      if (evidence) panel.append(listing(evidence));
      else if (unreadable || pending) panel.append(pendingCapture());
    }
    const message = el('p', statusText());
    message.setAttribute('role', 'status');
    panel.append(message);
    if (manual && (unreadable || !confirmedPendingCopy && (pending || needsFreshReview || !context && !saved))) {
      const entry = api.enteredJob;
      if (entry && entry.listing.goalId === scope.goalId && 'manual:' + entry.listing.listingId === scope.vacancyId) {
        panel.append(el('h3', entry.listing.title));
        if (entry.goalTitle) panel.append(el('p', entry.goalTitle));
        panel.append(el('p', 'Entered manually · Listing ID ' + entry.listing.listingId));
      }
    }
    if (needsFreshReview && !pending && !unreadable) {
      panel.append(button('Load packet', () => void reloadAfterClosure()));
    } else if (!context && !saved && (!recovery || (!pending && !unreadable))) {
      panel.append(button('Load packet', load));
    } else if (unreadable) {
      panel.append(button('Read save status again', open, true));
      if (preview) panel.append(exact(preview.reviewed));
    } else if (confirmedPendingCopy && pending) {
      confirmedCopyView(panel, confirmedPendingCopy, pending);
    } else if (pending) {
      const op = pending;
      panel.append(
        el('p', 'Check the outcome of this save before starting another. Checking will not save a second copy.'),
        button('Check this save', () => check(op), true),
      );
      if (checkedAbsent) {
        const actions = el('div');
        actions.className = 'retry-packet';
        actions.append(button('Retry the same save', () => save(op, true)));
        if (manual) {
          const explanation = el('p', 'If this version was already saved, Kareero will open it. Otherwise, closing stops this save and you’ll need to review the documents again. Earlier versions are kept.');
          explanation.id = 'unfinished-save-' + ++nextPacketLabel;
          const close = button('Close unfinished save', () => void closeUnfinished(op));
          close.setAttribute('aria-describedby', explanation.id);
          actions.append(explanation, close);
        }
        const retained = preview;
        if (conflict === op.operationId && retained?.operation?.operationId === conflict) {
          actions.append(
            el('p', 'Another version may have been saved first. Check for it and keep your own wording for review.'),
            button('Review against latest version', () => recoverReview(op, retained)),
          );
        }
        panel.append(actions);
      }
      if (preview) panel.append(exact(preview.reviewed));
    } else if (attachmentReview) {
      attachmentsView(panel, attachmentReview);
    } else if (saved) {
      savedView(panel, saved);
    } else if (preview?.operation) {
      const op = preview.operation;
      panel.append(
        el('h3', 'Review both documents'),
        exact(preview.reviewed),
        button('Save reviewed version', () => save(op), true),
        button('Return to editing', () => {
          preview = null;
          notice = '';
          draw(true);
        }),
      );
    } else if (!choosing) editor(panel);
    if (context && !pending && !unreadable && !needsFreshReview && !attachmentReview && (context.history.length || captured && choosing)) panel.append(historyPanel());
    panel.append(button('Back to listing', leaveListing));
    host.replaceChildren(panel);
    if (focus && !quietFinish) {
      // Settle our own reveal before tracking later keyboard and scroll changes.
      if (pending || localListing) focusInContext(heading);
      else heading.focus();
    }
  }
  async function load() {
    let loaded: PacketContext | undefined;
    await action('load', loadContext, current => {
      if (manual && recovery?.read() !== null) {
        unreadable = true;
        notice = 'Another save needs checking. Read the save status again for this listing.';
        draw(true);
        return;
      }
      context = current;
      draft = blank(current);
      choosing = captured && (current.history.length > 0 || !!returning);
      notice = '';
      loaded = current;
      draw(true);
    });
    if (!loaded || !returning || !alive || !host.isConnected || context !== loaded) return;
    const review = returning;
    const target = review.packet;
    returning = undefined;
    if (pending) return;
    try { validateCapturedPacketRecord(target); }
    catch {
      announce('The saved version you were returning to could not be verified. Choose a version from history or go back.');
      return;
    }
    const row = context.history.find(item => item.operationId === target.operation.operationId &&
      item.version === target.version && item.savedAt === target.savedAt);
    if (!row) {
      announce('The saved version you were returning to is unavailable. Choose a version from history or go back.');
      return;
    }
    try {
      validateCapturedVersion(context, target, { row });
    } catch {
      announce('The saved version you were returning to could not be verified. Choose a version from history or go back.');
      return;
    }
    if (busy || saved || !choosing) return;
    if (doc.activeElement !== host.querySelector('.packet-editor > h2')) {
      announce('Your place was kept. Open the saved version from history to continue.');
      return;
    }
    void action('open', () => api.get(scope, row.operationId), value => {
      if (!value) {
        announce('The saved version you were returning to could not be found. Choose a version from history or go back.');
        return;
      }
      validateCapturedVersion(context, value, { row });
      if (!sameCapturedVersion(target, value)) throw new Error('packet_response_unavailable');
      reviewedAttachments.set(value.operation.operationId, review);
      showVersion(value, '', true);
    });
  }
  function retire() {
    if (!alive) return;
    alive = false;
    checkedAbsent = false;
    continuationSequence++;
    cancelFeedback?.();
    closeAttachmentActions?.();
    visit?.stop();
    host.removeAttribute('aria-busy');
    closeFact?.();
    closeFact = null;
    closeApplication?.();
  }
  open();
  return { dispose: retire };
}
