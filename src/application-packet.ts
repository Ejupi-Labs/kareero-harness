import { enteredPacketRecovery } from './entered-packet-recovery';
import { departureWording } from './departure-wording';
import { manualPreparationEvidence } from './manual-preparation-evidence';
import { mountApplicationSend } from './application-send';
import { mountApplicationWays, packetPageLinks, type ApplicationWaysPanel } from './application-ways';
import {
  packetAdapter,
  isPacketOperation,
  sameCapturedAttachments,
  type CapturedAttachments,
  type PacketApi,
  type PacketContext,
  type PacketDraft,
  type FactWording,
  type HistoryItem,
  type Operation,
  type Preview,
  type Saved,
  type Reviewed,
} from './local-packets';
import {
  exactEvidence,
  matchesManualEvidence,
  validEvidenceSource,
  type AssessmentScope,
  type EvidenceSource,
  type ManualEvidenceExpectation,
} from './local-assessments';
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
import { followPacketVisit, updatePacketStatus, updateUnselectedPacketText } from './application-packet-visit';
import {
  focusWithoutMovingReadingPosition,
  focusWorkspaceControl,
  measureWorkspaceFocus,
  revealWorkspaceControl,
} from './workspace-focus';

export type ApplicationProfile = {
  factVisitState(): 'new' | 'resume' | 'review';
  openFact(place: HTMLElement, back: () => void): () => void;
};

let nextPacketLabel = 0;
const hiddenPacketAncestor = '[hidden], [inert], [aria-hidden="true"], details:not([open])';
const matchesSavedRow = (value: Saved, row: HistoryItem) =>
  value.operation.operationId === row.operationId && value.version === row.version && value.savedAt === row.savedAt;

function retainsKnownHistory(history: HistoryItem[], known: HistoryItem[]) {
  const byVersion = new Map(history.map(row => [row.version, row]));
  return byVersion.size === history.length &&
    new Set(history.map(row => row.operationId)).size === history.length &&
    known.every(row => {
      const current = byVersion.get(row.version);
      return current?.operationId === row.operationId && current.savedAt === row.savedAt;
    });
}

export function preventRepeatedPacketOpen(event: KeyboardEvent) {
  // Discard can restore Prepare before the Return that activated it is released.
  if (event.key === 'Enter' && event.repeat && !event.isComposing) event.preventDefault();
}

export type PacketDepartureApproval = { current(): boolean };
export type PacketDepartureRequest = (signal: AbortSignal, opener: HTMLElement | null, leavesGoal?: boolean) =>
  PacketDepartureApproval | false | Promise<PacketDepartureApproval | false>;
export type RegisterGoalPacket = (request: PacketDepartureRequest) => { changed(): void; dispose(): void };

export type PersonalPacketWord = { label: 'Name' | 'Contact details' | 'Motivation' | 'CV wording' | 'Cover letter wording'; text: string };

// Both manual entry points must retain the linked observation across profile reads.
export function mountEnteredApplication(
  host: HTMLElement, scope: AssessmentScope, back: () => void,
  expected: ManualEvidenceExpectation, profile?: ApplicationProfile,
  goalOwner?: { register: RegisterGoalPacket; reveal?: () => void },
) {
  let takePersonalWording: () => PersonalPacketWord[] = () => [];
  const packet = mountApplicationPacket(host, scope, back, packetAdapter(undefined, expected),
    undefined, undefined, undefined, undefined, profile, undefined, goalOwner,
    take => { takePersonalWording = take; });
  return { ...packet, takePersonalWording };
}

export function mountApplicationPacket(
  host: HTMLElement,
  scope: AssessmentScope,
  back: () => void,
  api: PacketApi = packetAdapter(),
  useInSession?: (item: Saved) => void,
  entry?: CapturedPacketEntry,
  continueToGmail?: (review: CapturedAttachments, stillHere: () => boolean, opener: HTMLButtonElement) => void,
  resume?: CapturedAttachments,
  profile?: ApplicationProfile,
  outerBack?: HTMLButtonElement,
  goalOwner?: { register: RegisterGoalPacket; reveal?: () => void },
  exposePersonalWording?: (take: () => PersonalPacketWord[]) => void,
) {
  const doc = host.ownerDocument;
  const captured = scope.vacancyId.startsWith('browser:');
  const manual = scope.vacancyId.startsWith('manual:');
  const localListing = captured || manual;
  const key = 'application-packet-pending.' + scope.goalId + '.' + scope.vacancyId;
  let closeFact: (() => void) | null = null;
  let application: { visit: ReturnType<typeof mountApplicationSend>; saved: Saved } | null = null;
  // Kept across redraws, so that a saved version is asked about once.
  const waysToApply = new Map<string, ApplicationWaysPanel>();
  let visit: ReturnType<typeof followPacketVisit> | undefined;
  let alive = true, busy = false, choosing = false, changed = false;
  let context: PacketContext, draft: PacketDraft;
  let verifiedManualHistory: PacketContext['history'] | undefined;
  let manualSavedHeading: HTMLHeadingElement | undefined;
  let cancelManualSavedHeading: (() => void) | undefined;
  // An operation already read in this visit must always return the same frozen copy.
  const observedManualVersions = new Map<string, Saved>();
  let preview: Preview | null = null, saved: Saved | null = null;
  let retainedManualDraft: { draft: PacketDraft; facts: PacketContext['facts']; personal: Map<string, PersonalPacketWord> } | null = null;
  let personalWording = new Map<string, PersonalPacketWord>();
  const personalExcluded = new Map<string, PersonalPacketWord>();
  let personalTaken = false;
  const excludedWording = new Map<string, { title: string; reason: string; cv: string; letter: string }>();
  let pending: Operation | null = null, checkedAbsent = false;
  let confirmedPendingCopy: Saved | null = null;
  let notice = '', storageWarning = '', marker: string | null = null;
  let confirmation: HTMLElement | null = null;
  let enteredTitleHeading: HTMLHeadingElement | undefined;
  let manualHistoryBusyPanel: HTMLElement | undefined;
  let departureFrom: HTMLButtonElement | null = null;
  let originalSelection: Saved | undefined;
  let cancelFeedback: (() => void) | undefined;
  let conflict: string | null = null;
  let settlingSave = false;
  let draftRevision = 0;
  let pendingDraftRevision: number | undefined;
  let goalVersion = 0;
  let cancelGoalChoice: (() => void) | undefined;
  const goalRegistration = goalOwner?.register(approveGoalDeparture);

  let attachmentReview: CapturedAttachments | null = null;
  const reviewedAttachments = new Map<string, CapturedAttachments>();
  let continuationSequence = 0;
  let attachmentEffect = false;
  let refreshAttachmentActions: (() => void) | undefined;
  let closeAttachmentActions: (() => void) | undefined;
  let returning = captured && resume ? structuredClone(resume) : undefined;
  let returnedVersion: Saved | undefined;

  function leaveListing() {
    goalStateChanged();
    if (manual) retire();
    else continuationSequence++;
    closeAttachmentActions?.();
    back();
  }
  const activationLifetime = new AbortController();
  let tab: KeyboardEvent | undefined;
  if (localListing) {
    let heldActivation: string | undefined;
    let manualDeparturePress: { key: string; code: string; control: HTMLButtonElement } | undefined;
    let movement = 0;
    const { signal } = activationLifetime;
    const win = doc.defaultView!;
    const interrupt = () => { movement++; tab = undefined; };
    doc.addEventListener('keydown', event => {
      interrupt();
      const inPacket = event.target instanceof Node && host.contains(event.target);
      const onOuterBack = !!outerBack?.isConnected && event.target === outerBack;
      tab = captured && inPacket && event.key === 'Tab' && !event.altKey && !event.ctrlKey && !event.metaKey && !event.isComposing
        ? event : undefined;
      if ((!inPacket && !onOuterBack) || (event.key !== 'Enter' && event.key !== ' ')) return;
      if (manual && !event.repeat && event.target instanceof HTMLButtonElement &&
          event.target.matches('[data-packet-back], [data-packet-decision]') && visibleManualPacket(event.target))
        manualDeparturePress = { key: event.key, code: event.code, control: event.target };
      const repeatsDeparture = !!manualDeparturePress && manualDeparturePress.key === event.key &&
        manualDeparturePress.code === event.code;
      if ((heldActivation === event.key || repeatsDeparture) && event.repeat) {
        event.preventDefault();
        event.stopImmediatePropagation();
      } else if (!event.repeat && (onOuterBack || event.target instanceof HTMLButtonElement &&
          (event.target.matches('[data-packet-review-save], [data-packet-read-document], [data-packet-open-version]') ||
            (captured && event.target.matches('[data-packet-back], [data-packet-decision]'))))) {
        heldActivation = event.key;
      }
    }, { capture: true, signal });
    doc.addEventListener('keyup', event => {
      if (heldActivation === event.key) heldActivation = undefined;
      if (event.key === 'Tab') tab = undefined;
      const press = manualDeparturePress;
      if (!press || press.key !== event.key || press.code !== event.code) return;
      manualDeparturePress = undefined;
      if (event.target instanceof HTMLButtonElement && event.target !== press.control &&
          event.target.matches('[data-packet-back], [data-packet-decision]') && visibleManualPacket(event.target)) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    }, { capture: true, signal });
    win.addEventListener('blur', () => {
      heldActivation = undefined;
      manualDeparturePress = undefined;
      interrupt();
    }, { signal });
    if (manual) doc.addEventListener('visibilitychange', () => {
      if (doc.hidden) manualDeparturePress = undefined;
    }, { signal });
    if (captured) for (const event of ['pointerdown', 'wheel', 'touchstart', 'touchmove', 'input', 'copy'])
      doc.addEventListener(event, interrupt, { capture: true, passive: true, signal });
    if (captured) doc.addEventListener('selectionchange', () => {
      if (doc.getSelection()?.isCollapsed === false) interrupt();
    }, { signal });
    if (captured) doc.addEventListener('focusin', event => {
      const key = tab;
      interrupt();
      const control = event.target;
      if (!key || key.defaultPrevented || !(control instanceof HTMLButtonElement) || !host.contains(control)) return;
      const savedVersion = control.matches('[data-packet-saved-version]');
      if (!savedVersion &&
          !control.matches('[data-packet-review-control], [data-packet-review-save], [data-packet-decision]')) return;
      const row = savedVersion ? control.closest('li') : null;
      const list = row?.parentElement;
      const history = list?.closest('.packet-history');
      const packet = history?.closest('.captured-packet');
      const owner = movement;
      const currentVersion = () => {
        if (!row || !list || !history || !packet || !doc.hasFocus() ||
            !control.isConnected || control.parentElement !== row || row.parentElement !== list ||
            list.parentElement !== history || history.parentElement !== packet || packet.parentElement !== host ||
            !control.matches('[data-packet-saved-version]') || control.matches(':disabled, [aria-disabled="true"]') ||
            control.closest('[hidden], [inert], [aria-hidden="true"]')) return false;
        return [control, row].every(element => {
          const style = win.getComputedStyle(element);
          const box = element.getBoundingClientRect();
          return style.display !== 'none' && style.visibility === 'visible' && box.width > 0 && box.height > 0;
        });
      };
      const current = () => !signal.aborted && owner === movement && !doc.hidden && host.contains(control)
        && doc.activeElement === control && doc.getSelection()?.isCollapsed !== false
        && (!savedVersion || currentVersion());
      if (savedVersion && !current()) return;
      const geometry = () => {
        const rect = control.getBoundingClientRect();
        const top = win.visualViewport?.offsetTop ?? 0;
        return { rect, top, bottom: top + (win.visualViewport?.height ?? win.innerHeight), x: win.scrollX, y: win.scrollY };
      };
      const followsFocus = (previous: ReturnType<typeof geometry>, next: ReturnType<typeof geometry>) => {
        const shift = next.y - previous.y;
        return previous.x === next.x && previous.top === next.top && previous.bottom === next.bottom
          && Math.abs(previous.rect.height - next.rect.height) <= 1
          && Math.abs(previous.rect.top - next.rect.top - shift) <= 1
          && (shift === 0 || (shift > 0 ? previous.rect.bottom + 10 > previous.bottom : previous.rect.top - 10 < previous.top));
      };
      const start = geometry();
      // The WebKit default Tab scroll can arrive after the first frame.
      win.requestAnimationFrame(() => {
        if (!current()) return;
        const first = geometry();
        if (!followsFocus(start, first)) return;
        win.requestAnimationFrame(() => {
          if (current() && followsFocus(first, geometry()))
            revealWorkspaceControl(control, row ?? control.closest('.packet-confirm'));
        });
      });
    }, { capture: true, signal });
  }

  function warnPersistence() {
    storageWarning = 'This device could not keep the save reference. Check the saved versions before starting again.';
  }
  const recovery = localListing ? enteredPacketRecovery(doc, scope, key) : null;
  let unreadable = false;
  let freshReviewReason: string | null = null;
  let preserveFocus = false;
  const closedNotice = 'Unfinished save closed. No new version was saved.';
  const refusedNotice = 'The reviewed version can no longer be saved.';
  const retainedDraftNotice = 'Your unsaved draft is still here in this application.';

  function here() {
    return alive && (!manual || host.isConnected);
  }

  function visibleManualPacket(node: Element | null) {
    return !!node?.isConnected && node.closest('.packet-editor') === host.firstElementChild &&
      !doc.hidden && !node.closest(hiddenPacketAncestor);
  }

  function focusOutsidePacket() {
    const active = doc.activeElement;
    return !!active && active !== doc.body && active !== doc.documentElement && !host.contains(active);
  }

  function readingPacket() {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed) return false;
    for (let index = 0; index < selection.rangeCount; index++)
      if (selection.getRangeAt(index).intersectsNode(host)) return true;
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
        retainDifferentDraft();
        unreadable = true;
        notice = 'Kareero could not read the previous save for this listing. Try again before preparing a new version.';
        draw(true);
        return;
      }
      unreadable = false;
      if (manual && current && (!pending || !exactEvidence(pending, current))) {
        retainDifferentDraft(current);
        pendingDraftRevision = undefined;
      }
      if (current && ((pending && !recovery.matches(pending)) ||
          (preview?.operation && (current.operationId !== preview.operation.operationId ||
            current.digest !== preview.operation.digest)))) {
        retainDifferentDraft(current);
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
      if (manual && freshReviewReason) {
        draw(true);
        void reloadManualReview();
        return;
      }
      if (manual && !saved && !freshReviewReason && !choosing && changed &&
          retainedManualDraft && exactEvidence(retainedManualDraft.draft, draft)) {
        // The editor already owns these words. The next interruption must capture its later edits.
        retainedManualDraft = null;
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
    draw(localListing);
    if (manual && freshReviewReason) void reloadManualReview();
    else load();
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
      pendingDraftRevision = undefined;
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
    return [confirmed, notice, storageWarning, retainedManualDraft && (pending || unreadable || freshReviewReason)
      ? retainedDraftNotice : ''].filter(Boolean).join(' ');
  }

  function announce(text: string) {
    notice = text;
    const status = host.querySelector<HTMLElement>('.packet-editor [role=status]');
    cancelFeedback?.();
    if (status) cancelFeedback = updatePacketStatus(status, statusText());
  }
  function retainDifferentDraft(attempt?: Operation) {
    if (!manual || retainedManualDraft || !changed || !context || !draft) return;
    const ownPending = pendingDraftRevision === draftRevision ? pending : null;
    if (attempt ? exactEvidence(preview?.operation ?? ownPending, attempt) : ownPending) return;
    const facts = context.facts.filter(fact => draft.facts.some(pick => pick.id === fact.id && pick.revision === fact.revision));
    retainedManualDraft = structuredClone({ draft, facts, personal: personalWording });
  }
  function el<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    return node;
  }
  function button(label: string, run: () => void, primary = false, duringRead = false) {
    const b = el('button', label);
    b.type = 'button';
    b.className = primary ? 'button button-primary' : 'button button-secondary';
    b.onclick = () => {
      // A hidden choice must expire even when the shared visibility guard skips its action.
      if (manual && departureFrom && confirmation?.contains(b) && !visibleManualPacket(b)) {
        confirmation.remove();
        confirmation = departureFrom = null;
        return;
      }
      // The fact visit suspends application actions, not the choice to leave the goal.
      if ((!closeFact || b.hasAttribute('data-packet-departure')) && !b.disabled && here() && host.contains(b) && b.getAttribute('aria-disabled') !== 'true'
        && !b.closest('[hidden], [inert]') && (!busy || duringRead)) run();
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
    input.addEventListener('focus', () => {
      // focus precedes focusin, which consumes this Tab before the next destination.
      if (captured && alive && host.contains(row) && ((tab && !tab.defaultPrevented) || input.matches(':focus-visible')))
        revealWorkspaceControl(input, row);
    });
    return row;
  }
  function ownsQuestion(control: HTMLElement) {
    return !localListing || (!closeFact && here() && host.isConnected && host.contains(control));
  }
  function markPersonal(key: string, label: PersonalPacketWord['label'], text: string) {
    if (!manual || !exposePersonalWording) return;
    if (text) personalWording.set(key, { label, text });
    else personalWording.delete(key);
  }
  function personalFactKey(fact: FactWording, field: 'cv' | 'letter') {
    return fact.id + ':' + fact.revision + ':' + field;
  }
  function personalDraftWords(words: PacketDraft, owned: Map<string, PersonalPacketWord>) {
    const values: Array<[string, string]> = [['name', words.name], ['contact', words.contact], ['narrative', words.narrative]];
    for (const fact of words.facts)
      for (const field of ['cv', 'letter'] as const) values.push([personalFactKey(fact, field), fact[field]]);
    return values.flatMap(([key, text]) => {
      const entry = owned.get(key);
      return entry?.text === text ? [entry] : [];
    });
  }
  function takePersonalWording() {
    if (!alive || !manual || personalTaken) return [];
    personalTaken = true;
    const retained = retainedManualDraft;
    const candidates = [
      ...(draft && changed ? personalDraftWords(draft, personalWording) : []),
      ...(retained ? personalDraftWords(retained.draft, retained.personal) : []),
      ...personalExcluded.values(),
    ];
    return [...new Map(candidates.map(word => [JSON.stringify(word), word])).values()];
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
  function source(s: EvidenceSource, headingText?: string) {
    if (s.manualObservation) return manualPreparationEvidence(doc, s, headingText);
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
    let firstBody: HTMLParagraphElement | undefined;
    for (const p of paragraphs) {
      if (p.style === 'body') {
        const paragraph = el('p', p.text);
        firstBody ??= paragraph;
        section.append(paragraph);
      } else section.append(el('h4', p.text));
    }
    return firstBody;
  }
  function exact(review: Reviewed, canRead = localListing, ownsCopy?: () => boolean, version?: number,
    savedLabel?: string) {
    const part = el('section');
    const suffix = version === undefined ? '' : ' · Version ' + version;
    const navigation = canRead ? el('div') : undefined;
    if (navigation) {
      navigation.className = 'packet-document-actions';
      part.append(navigation);
    }
    if (!captured) part.append(source(review.source));
    part.append(factEvidence(review));
    for (const [name, label, paragraphs] of [
      ['CV', 'Read CV', review.documents.cv],
      ['Cover letter', 'Read cover letter', review.documents.letter],
    ] as const) {
      const section = el('section');
      const heading = el('h3', name + suffix);
      let savedVersion: HTMLParagraphElement | undefined;
      if (savedLabel) {
        savedVersion = el('p', savedLabel);
        savedVersion.className = 'packet-document-version';
        savedVersion.id = 'application-packet-document-version-' + ++nextPacketLabel;
        heading.setAttribute('aria-describedby', savedVersion.id);
        section.append(savedVersion);
      }
      section.append(heading);
      const firstBody = documentText(section, paragraphs);
      part.append(section);
      if (navigation) {
        heading.tabIndex = -1;
        heading.classList.add('packet-document-heading');
        const read = button(label + suffix, () => {
          const canJump = () => alive && host.contains(heading) && doc.getSelection()?.isCollapsed !== false
            && (!manual || visibleManualPacket(heading))
            && (ownsCopy ? visibleManualPacket(read) && ownsCopy() : !pending || (manual && saved?.reviewed === review));
          if (!canJump()) return;
          if (manual) focusWithoutMovingReadingPosition(heading);
          else heading.focus({ preventScroll: true });
          if (doc.activeElement === heading && canJump()) {
            if (savedVersion) revealWorkspaceControl(heading, savedVersion, firstBody);
            else revealWorkspaceControl(heading, firstBody);
          }
        });
        read.setAttribute('data-packet-read-document', '');
        navigation.append(read);
      }
    }
    return part;
  }
  function correct(d: PacketDraft, previousFacts: PacketContext['facts'] = []) {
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
    const current = draft.facts.filter(pick => {
      const currentFact = context.facts.find(fact => fact.id === pick.id);
      const prior = previousFacts.find(fact => fact.id === pick.id && fact.revision === pick.revision);
      if (currentFact?.revision === pick.revision && (!manual || !prior || exactEvidence(currentFact, prior))) return true;
      if (manual && (pick.cv || pick.letter)) {
        for (const field of ['cv', 'letter'] as const) {
          const key = personalFactKey(pick, field);
          const word = personalWording.get(key);
          if (word?.text === pick[field]) personalExcluded.set(key, word);
        }
        excludedWording.set(pick.id + ':' + pick.revision, {
          title: prior?.contribution ?? 'Previously selected fact',
          reason: currentFact ? 'This confirmed fact changed.' : 'This confirmed fact is no longer available.',
          cv: pick.cv, letter: pick.letter,
        });
      }
      return false;
    });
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
      }, false, undefined, report);
    }

    function openProfile() {
      if (closeFact || !host.isConnected || !host.contains(prompt)) return;
      goalStateChanged();
      // An open choice would be suspended with the other controls and could not be answered.
      confirmation?.remove();
      confirmation = departureFrom = null;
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
          goalStateChanged();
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

  function excludedWordingSection() {
    const region = el('section');
    region.className = 'packet-excluded-wording';
    const heading = el('h3', 'Wording excluded from the documents');
    heading.id = 'packet-excluded-wording-' + ++nextPacketLabel;
    region.setAttribute('aria-labelledby', heading.id);
    region.append(heading);
    for (const { title, reason, cv, letter } of excludedWording.values()) {
      region.append(el('h4', title), el('p', reason));
      const words = el('dl');
      if (cv) words.append(el('dt', 'CV wording'), el('dd', cv));
      if (letter) words.append(el('dt', 'Cover letter wording'), el('dd', letter));
      region.append(words);
    }
    return region;
  }
  function editor(panel: HTMLElement, target: HTMLElement | DocumentFragment = panel) {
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
      target.append(label);
    }
    const selected = context.postings.find((p) => p.selection.revision === draft.selection.revision);
    if (selected && !captured) {
      const evidence = selected.source;
      const hasOriginalTitle = manual && enteredTitleHeading && enteredTitleHeading.parentElement === panel &&
        !enteredTitleHeading.closest('[hidden], [inert], [aria-hidden="true"]') &&
        enteredTitleHeading.textContent === evidence.listingTitle && api.enteredJob &&
        validEvidenceSource(evidence, scope) && matchesManualEvidence(evidence, api.enteredJob);
      target.append(source(evidence, hasOriginalTitle ? 'Listing details' : undefined));
    }
    const canAdd = localListing && !context.facts.length && !!selected && !!profile;
    let experience = target;
    const choices = el('div');
    if (canAdd) {
      experience = el('section');
      experience.setAttribute('aria-label', 'Application experience and answers');
      target.append(experience);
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
          markPersonal('name', 'Name', v);
        },
        150,
        false,
      ),
      field(
        'Contact details (optional)',
        draft.contact,
        (v) => {
          draft.contact = v;
          markPersonal('contact', 'Contact details', v);
        },
        600,
      ),
      field(
        'Why are you applying?',
        draft.narrative,
        (v) => {
          draft.narrative = v;
          markPersonal('narrative', 'Motivation', v);
          draft.narrativeApproved = false;
          approve.input.checked = false;
        },
        2400,
      ),
      approve.l,
    );
    if (canAdd) experience.append(choices);
    function showFacts(place: HTMLElement | DocumentFragment) {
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
          else if (!on) {
            draft.facts = draft.facts.filter((p) => p.id !== f.id);
            if (current) for (const field of ['cv', 'letter'] as const) personalWording.delete(personalFactKey(current, field));
          }
          if (localListing) syncWordings();
          else {
            draw();
            panelFocus('fact-' + f.id);
          }
        });
        chooser.input.dataset.packetFocus = 'fact-' + f.id;
        available.append(chooser.l, el('p', f.source + ' · confirmed ' + f.confirmedAt));
      }
      place.append(available);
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
            markPersonal(personalFactKey(p, k), label, v);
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
    if (!canAdd) showFacts(target);
    if (captured) review.setAttribute('data-packet-review-control', '');
    const wordingGroups = new Map<FactWording, NonNullable<ReturnType<typeof wordingGroup>>>();
    function syncWordings(container: HTMLElement | DocumentFragment = panel) {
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
        if (item.group.nextSibling !== next) container.insertBefore(item.group, next);
        next = item.group;
      }
    }
    if (localListing) {
      target.append(review);
      syncWordings(target);
    } else {
      draft.facts.forEach((p, index) => {
        const item = wordingGroup(p, index);
        if (item) target.append(item.group);
      });
      target.append(review);
    }
  }
  function edited() {
    changed = true;
    draftRevision++;
    goalStateChanged();
    confirmation?.remove();
    confirmation = null;
    departureFrom = null;
  }
  const progress = {
    load: 'Loading the listing and saved versions…',
    open: 'Opening the saved CV and letter…',
    revise: 'Checking the latest listing and career facts…',
    facts: 'Checking confirmed career facts for this application…',
    resume: 'Checking the current listing, facts and saved versions…',
    review: 'Preparing both documents for review…',
    save: 'Saving the reviewed CV and letter…',
    check: 'Checking this save…',
    close: 'Closing the unfinished save…',
    reload: 'Loading the current listing and saved versions…',
    export: 'Exporting the Word documents…',
    attachments: 'Checking the two Word attachments…',
  };
  async function action<T>(
    kind: keyof typeof progress,
    read: () => Promise<T>,
    finish: (value: T) => void,
    retry = false,
    settleInPlace?: () => void,
    report = announce,
  ) {
    if (busy || !here()) return;
    const manualResult = manual && (kind === 'open' || kind === 'save' || kind === 'resume');
    const resultOwner = manualResult ? host.firstElementChild : null;
    const ownsResult = () => !manualResult || visibleManualPacket(resultOwner);
    if (!ownsResult()) return;
    busy = true;
    settlingSave = kind === 'save' || (manual && (kind === 'check' || kind === 'close'));
    goalStateChanged();
    // In-place Save protects the commands individually. Its status must
    // remain live outside any aria-busy subtree.
    if (!settleInPlace) host.setAttribute('aria-busy', 'true');
    const reloadReason = kind === 'reload' ? freshReviewReason : null;
    report(reloadReason ? reloadReason + ' ' + progress.reload : progress[kind]);
    visit = followPacketVisit(host);
    let reloadManualDraft = false;
    const manualRead = manual && (kind === 'load' || kind === 'check' || kind === 'close' || kind === 'reload');
    function mayFinish() {
      if (manualResult && readingPacket()) return false;
      if (manualRead && focusOutsidePacket()) {
        if (readingPacket()) return false;
        preserveFocus = true;
        return true;
      }
      return visit!.current();
    }
    try {
      const result = await read();
      if (!here() || !ownsResult()) return;
      if (kind !== 'export' && !mayFinish()) {
        report(confirmedPendingCopy ? 'Your place was kept. You can check the receipt again.' :
          pending ? 'Check this save to confirm the result.' : reloadReason
            ? reloadReason + ' Your place was kept. Load the packet again to continue.'
            : 'Your place was kept. Choose the action again to continue.');
        return;
      }
      finish(result);
    } catch (error) {
      if (!here() || !ownsResult()) return;
      const code = typeof error === 'object' && error && 'code' in error ? String(error.code) : '';
      const refused = ['stale_fact', 'stale_evidence', 'packet_review_expired'].includes(code);
      if (pending && recovery && (kind === 'save' || kind === 'check' || kind === 'close') && !stillCurrent(pending)) {
        if (mayFinish()) draw(true);
        else announce(notice);
        return;
      }
      if (kind === 'save' && code === 'packet_conflict' && pending && captured) conflict = pending.operationId;
      if (kind === 'save' && !retry && (refused || (!recovery && !captured && code === 'packet_conflict')) &&
          visit.current() && remember(null)) {
        const retained = preview?.reviewed.draft;
        preview = null;
        if (manual) {
          if (retained) draft = structuredClone(retained);
          freshReviewReason = refusedNotice;
          notice = freshReviewReason;
          reloadManualDraft = true;
          draw(true);
        } else {
          choosing = !retained && !!context?.history.length;
          notice = refusedNotice + ' Check the current listing and facts, then review again.';
          if (retained) correct(retained);
          draw(true);
          if (retained) offerRefresh();
        }
      } else if (kind === 'save' && retry && code === 'packet_review_expired') {
        announce('The review expired. The earlier save may still finish. Check it again before making another version.');
      } else if (reloadReason) {
        if (recovery?.read() !== null) unreadable = true;
        const feedback = reloadReason + (unreadable
          ? ' Read the current save status before continuing.'
          : ' The listing and facts could not be loaded. Load the packet again or go back.');
        if (unreadable && mayFinish()) {
          notice = feedback;
          draw(true);
        } else announce(feedback);
      } else if (confirmedPendingCopy && kind === 'check') {
        report('Kareero could not verify the receipt again.');
      } else if (pending && kind !== 'load' && !(confirmedPendingCopy && kind === 'export')) {
        report('Kareero could not confirm this save. Check the same save before starting another.');
      } else if (kind === 'load') {
        announce('The listing or saved versions could not be verified. Load the packet again or go back.');
      } else if (kind === 'facts') {
        report('Kareero could not verify the listing and facts. Your answers are still here. Check again.');
      } else if (kind === 'resume') {
        announce('The current listing or saved versions could not be verified. Your draft and saved copy are still here.');
      } else if (kind === 'open' || kind === 'revise') {
        announce('Kareero could not verify this version. Your work is still here. Try again or go back.');
        if (manual && kind === 'open') offerManualHistoryLoad();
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
      preserveFocus = false;
      visit?.stop();
      visit = undefined;
      if (alive) {
        busy = false;
        settlingSave = false;
        goalStateChanged();
        host.removeAttribute('aria-busy');
        settleInPlace?.();
      }
    }
    if (reloadManualDraft && here()) await reloadManualReview();
  }
  function offerRefresh() {
    const panel = host.querySelector<HTMLElement>('.packet-editor');
    if (!panel || panel.querySelector('.refresh-packet')) return;
    const refresh = button('Refresh listing and facts', () => revise(draft));
    refresh.classList.add('refresh-packet');
    panel.querySelector('[role=status]')?.after(refresh);
  }
  function loadContext() {
    if (manual) {
      verifiedManualHistory = undefined;
      updateManualSavedHeading();
    }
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
    if (manual && !manualHistoryCanOpen()) return;
    const original = captured ? saved : null;
    void action('revise', loadContext, current => {
      if (manual && !manualHistoryCanOpen()) return;
      if (original) {
        const row = current.history.find(item => item.operationId === original.operation.operationId);
        if (!row) {
          announce('This saved version is missing from the latest history. You can still export the recovered copy.');
          return;
        }
        validateCapturedVersion(current, original, { row });
      }
      const previousFacts = context?.facts;
      context = current;
      if (manual) verifiedManualHistory = current.history;
      notice = '';
      correct(words, previousFacts);
      draw(true);
    });
  }
  function showVersion(value: Saved, message = '', destination: 'opened version' | 'saved receipt' | 'attachment handback' = 'opened version') {
    attachmentReview = null;
    returnedVersion = destination === 'attachment handback' ? value : undefined;
    if (manual && !observedManualVersions.has(value.operation.operationId))
      observedManualVersions.set(value.operation.operationId, structuredClone(value));
    freshReviewReason = null;
    // A version opened again is asked about again: what works for it may have changed.
    if (destination === 'opened version') {
      waysToApply.get(value.operation.operationId)?.dispose();
      waysToApply.delete(value.operation.operationId);
    }
    saved = value;
    if (entry?.origin === 'agent' && value.operation.operationId === entry.packet?.operationId)
      originalSelection = value;
    choosing = false;
    changed = retainedManualDraft !== null;
    preview = null;
    notice = message;
    if (destination === 'attachment handback' && currentCapturedVersion(context, value)) {
      draw();
      panelFocus('review-attachments', true);
    } else draw(destination === 'saved receipt' ? destination : true);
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
  function accept(value: Saved, operation: Operation, focusReceipt = false) {
    if (manual && pending !== operation) return;
    if (!stillCurrent(operation)) {
      draw(true);
      return;
    }
    if (captured) {
      if (context) validateCapturedVersion(context, value, { operation, preview });
      else validateRecoveredCapture(scope, entry, operation, value);
    }
    if (manual) {
      const exactReview = !preview?.operation || (exactEvidence(preview.operation, operation) &&
        exactEvidence(value.reviewed, preview.reviewed) && value.version === preview.reviewed.draft.baseVersion + 1);
      if (!exactEvidence(value.operation, operation) || !exactReview || contradictsKnownManualVersion(value))
        throw new Error('packet_response_unavailable');
    }
    const replacedDraft = manual && !retainedManualDraft && pendingDraftRevision === draftRevision;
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
        const retained = stillCurrent(operation);
        if (retained) notice = '';
        draw(focusReceipt && retained ? 'saved receipt' : true);
      } else announce('Another save needs checking. Return to this listing to check it.');
      return;
    }
    confirmedPendingCopy = null;
    if (replacedDraft) {
      excludedWording.clear();
      personalWording.clear();
    }
    if (context) {
      const row = { version: value.version, savedAt: value.savedAt, operationId: value.operation.operationId };
      const history = [row, ...context.history.filter(v => v.operationId !== row.operationId)]
        .sort((a, b) => b.version - a.version);
      context = { ...context, history };
    }
    showVersion(value, focusReceipt ? '' : 'Version ' + value.version + ' saved on this device.',
      focusReceipt ? 'saved receipt' : 'opened version');
  }
  function save(op: Operation, retry = false, reviewButton?: HTMLButtonElement) {
    if (manual && !visibleManualPacket(host.firstElementChild)) return;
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
            const matchingReview = exactEvidence(reservation, op);
            if (!matchingReview) {
              retainDifferentDraft(reservation);
              preview = null;
            }
            pending = reservation;
            pendingDraftRevision = matchingReview ? draftRevision : undefined;
          }
          checkedAbsent = false;
          notice = 'Another save for this listing needs a check first. No new save was started.';
          draw(true);
          return;
        }
        if (manual) pendingDraftRevision = draftRevision;
      }
      pending = op;
      checkedAbsent = false;
    } else if (!remember(op)) {
      announce('Another save needs checking. Return to this listing to check it.');
      return;
    }
    if (!reviewButton) {
      draw(true);
      void action('save', () => api.save(op), value => accept(value, op, manual && !retry), retry);
      return;
    }
    // Preserve the approved documents and the occupied Save control during
    // recording. A pending result requires a different deliberate action.
    for (const control of host.querySelectorAll<HTMLButtonElement>('.packet-editor button')) {
      if (!control.hasAttribute('data-packet-back')) control.setAttribute('aria-disabled', 'true');
    }
    void action('save', () => api.save(op), value => accept(value, op, captured), retry, () => {
      if (pending !== op || !host.contains(reviewButton)) return;
      reviewButton.removeAttribute('data-packet-review-save');
      const next = unreadable
        ? button('Read save status again', open, true)
        : button('Check this save', () => { if (pending === op) check(op); }, true);
      reviewButton.after(next);
      for (const control of host.querySelectorAll<HTMLButtonElement>('.packet-editor button[aria-disabled=true]'))
        control.tabIndex = -1;
    });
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
      } else if (localListing && (context?.history.some(row => row.operationId === op.operationId) ||
        observedManualVersions.has(op.operationId))) {
        announce('Saved history and the receipt disagree. Check this save again before continuing.');
      } else {
        checkedAbsent = true;
        notice = 'No receipt was found for this save.';
        draw(true);
      }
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
      if (saved && retainedManualDraft) {
        notice = closedNotice;
        draw(true);
        return;
      }
      preview = saved = null;
      freshReviewReason = closedNotice;
      notice = closedNotice;
      closed = true;
      draw(true);
    });
    if (closed && here()) await reloadManualReview();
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
  async function reloadManualReview() {
    const reason = freshReviewReason;
    if (!manual || !recovery || !here() || !reason || pending) return;
    function slotAvailable() {
      if (recovery?.read() === null) return true;
      unreadable = true;
      notice = reason + ' Read the current save status before continuing.';
      return false;
    }
    if (!slotAvailable()) {
      draw(!focusOutsidePacket());
      return;
    }
    await action('reload', loadContext, current => {
      if (!slotAvailable()) {
        draw(true);
        return;
      }
      if (retainedManualDraft && !admitDraftContext(current, retainedManualDraft.facts)) {
        announce(reason + ' The current listing, facts or saved versions could not be verified. Your draft is still here.');
        return;
      }
      const previousFacts = retainedManualDraft?.facts ?? context?.facts;
      context = current;
      freshReviewReason = null;
      verifiedManualHistory = current.history;
      notice = reason + ' Review the documents again before saving.';
      const words = retainedManualDraft?.draft ?? draft;
      if (retainedManualDraft) personalWording = retainedManualDraft.personal;
      retainedManualDraft = null;
      if (words) correct(words, previousFacts);
      else draft = blank(current);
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
  function goalStateChanged() {
    goalVersion++;
    goalRegistration?.changed();
    cancelGoalChoice?.();
  }
  function safeGoalDeparture() {
    if (settlingSave) return false;
    if (manual && recovery) return !unreadable && (pending ? recovery.matches(pending) : recovery.read() === null);
    if (!pending) return true;
    try { return doc.defaultView?.localStorage.getItem(key) === JSON.stringify(pending); }
    catch { return false; }
  }
  function hasUncoveredDraft() {
    return retainedManualDraft !== null || (changed && (!pending || (manual && pendingDraftRevision !== draftRevision)));
  }
  function approveGoalDeparture(signal: AbortSignal, opener: HTMLElement | null, leavesGoal = true): ReturnType<PacketDepartureRequest> {
    if (signal.aborted || !alive || !host.isConnected) return false;
    if (!safeGoalDeparture()) {
      goalOwner?.reveal?.();
      announce(settlingSave ? 'Stay on this application while the save is in progress.'
        : 'Stay on this application to check this save. The original save reference is unavailable.');
      if (saved && retainedManualDraft && !pending) offerManualSaveStatus(saved);
      return false;
    }
    const version = goalVersion;
    const currentVisit = () => !signal.aborted && alive && host.isConnected && goalVersion === version && safeGoalDeparture();
    if (application) {
      const owned = application;
      const panel = owned.visit.departurePanel();
      const current = () => currentVisit() && application === owned && saved === owned.saved && !changed &&
        !pending && !!panel && owned.visit.departurePanel() === panel;
      if (current()) return { current };
      goalOwner?.reveal?.();
      owned.visit.explainHeldDeparture();
      return false;
    }

    const panel = host.querySelector<HTMLElement>('.packet-editor');
    const current = () => currentVisit() && !!panel && panel.parentElement === host;
    if (!panel || !current()) return false;
    if (!hasUncoveredDraft()) return { current };

    confirmation?.remove();
    confirmation = departureFrom = null;
    cancelGoalChoice?.();
    goalOwner?.reveal?.();
    const title = api.enteredJob?.listing.title
      ?? context.postings.find(posting => posting.selection.revision === draft.selection.revision)?.source.listingTitle
      ?? context.postings[0].source.listingTitle;
    return new Promise<PacketDepartureApproval | false>(resolve => {
      const group = el('div');
      group.className = 'packet-confirm';
      const finish = (decision: PacketDepartureApproval | false) => {
        if (cancelGoalChoice !== cancel) return;
        cancelGoalChoice = undefined;
        signal.removeEventListener('abort', cancel);
        group.remove();
        resolve(decision);
      };
      const cancel = () => finish(false);
      const eligible = () => current() && panel.contains(group) && !doc.hidden && !group.closest(hiddenPacketAncestor);
      const keep = button('Keep editing', () => {
        if (!eligible()) { cancel(); return; }
        const ownedFocus = group.contains(doc.activeElement);
        cancel();
        if (!ownedFocus) return;
        const target = opener?.isConnected && !opener.closest(hiddenPacketAncestor)
          ? opener : panel.querySelector<HTMLElement>(':scope > h2')!;
        focusWithoutMovingReadingPosition(target);
        if (manual && current() && doc.activeElement === target && doc.getSelection()?.isCollapsed !== false)
          revealWorkspaceControl(target);
      }, false, true);
      const discard = button('Discard edits and continue', () => {
        if (eligible()) finish({ current });
        else cancel();
      }, false, true);
      const warning = el('p', departureWording(opener, leavesGoal) + ' will discard your unsaved edits for ' + title + '.');
      warning.id = 'packet-goal-departure-' + ++nextPacketLabel;
      for (const control of [keep, discard]) {
        control.setAttribute('data-packet-decision', '');
        control.setAttribute('data-packet-departure', '');
        control.setAttribute('aria-describedby', warning.id);
        control.addEventListener('keydown', event => {
          if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
        });
      }
      group.append(warning, keep, discard);
      cancelGoalChoice = cancel;
      signal.addEventListener('abort', cancel, { once: true });
      panel.append(group);
      if (manual) focusWithoutMovingReadingPosition(keep);
      else keep.focus({ preventScroll: true });
      if (!eligible() || doc.activeElement !== keep) { cancel(); return; }
      revealWorkspaceControl(keep, group);
    });
  }
  function requestBack(from: HTMLButtonElement) {
    if (!alive || !host.isConnected || !from.isConnected) return;
    if (manual && !visibleManualPacket(from)) return;
    if (!hasUncoveredDraft()) {
      leaveListing();
      return;
    }
    if (departureFrom === from && confirmation?.isConnected) return;
    protectDraft(from, 'go back', leaveListing, true);
  }
  function protectDraft(from: HTMLButtonElement, choice: string, run: () => void, departure = false) {
    goalStateChanged();
    confirmation?.remove();
    confirmation = null;
    departureFrom = null;
    if (!changed) {
      run();
      return;
    }
    const group = el('div');
    group.className = 'packet-confirm';
    const manualDeparture = manual && departure;
    const current = () => confirmation === group && host.contains(group) && from.isConnected &&
      (!manualDeparture || (visibleManualPacket(from) && visibleManualPacket(group)));
    const close = (restoreFocus = true) => {
      const allowed = current();
      if (!allowed && (!manualDeparture || confirmation !== group)) return false;
      group.remove();
      confirmation = null;
      departureFrom = null;
      if (allowed && restoreFocus) {
        if (manualDeparture) focusWithoutMovingReadingPosition(from);
        else from.focus(departure ? { preventScroll: true } : undefined);
      }
      return allowed;
    };
    const keep = button('Keep editing', () => {
      if (close() && departure && doc.activeElement === from && doc.getSelection()?.isCollapsed !== false)
        revealWorkspaceControl(from);
    }, false, departure);
    const discard = button('Discard edits and ' + choice, () => { if (close(!manualDeparture)) run(); }, false, departure);
    const warning = departure
      ? 'Going back to ' + (entry?.origin === 'agent' || outerBack ? 'the agent session' : 'the listing') + ' will discard your unsaved edits.'
      : 'Your edits have not been saved. Changing versions will discard them.';
    const explanation = el('p', warning);
    if (departure) {
      explanation.id = 'packet-back-warning-' + ++nextPacketLabel;
      keep.setAttribute('aria-describedby', explanation.id);
      discard.setAttribute('aria-describedby', explanation.id);
    }
    group.append(explanation, keep, discard);
    if (departure) {
      departureFrom = from;
      keep.setAttribute('data-packet-decision', '');
      discard.setAttribute('data-packet-decision', '');
      for (const control of [keep, discard]) control.setAttribute('data-packet-departure', '');
      for (const control of [keep, discard]) control.addEventListener('keydown', event => {
        if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
      });
    }
    if (host.contains(from)) from.after(group);
    else host.querySelector('.packet-editor')?.append(group);
    confirmation = group;
    if (departure) {
      if (manualDeparture) focusWithoutMovingReadingPosition(keep);
      else keep.focus({ preventScroll: true });
      if ((!manualDeparture || current()) && doc.activeElement === keep && doc.getSelection()?.isCollapsed !== false)
        revealWorkspaceControl(keep, group);
    } else keep.focus();
  }
  function historyPanel() {
    const history = el('section');
    history.className = 'packet-history';
    const heading = el('h3', 'Saved versions');
    if (manual) {
      heading.id = 'application-packet-history-heading-' + ++nextPacketLabel;
      history.setAttribute('aria-labelledby', heading.id);
    }
    history.append(heading);
    const selected = captured ? selectedPacketVersion(context, entry, originalSelection) : null;
    if (entry?.origin === 'agent' && entry.packet && selected === null)
      history.append(el('p', 'The version selected in this session could not be confirmed.'));
    const versions = el('ol');
    if (!context.history.length) history.append(el('p', 'No saved versions were found for this listing.'));
    // Keep the list available to assistive technology when the visual markers are hidden.
    if (localListing) versions.setAttribute('role', 'list');
    for (const [index, item] of context.history.entries()) {
      const row = el('li');
      if (localListing) row.setAttribute('role', 'listitem');
      function readVersion() {
        if (manual && (!visibleManualPacket(open) || !manualHistoryCanOpen())) return;
        void action('open', () => api.get(scope, item.operationId), value => {
          if (manual && !manualHistoryCanOpen()) return;
          if (!value) {
            announce(manual
              ? 'This version could not be found. Load the packet again or go back to the listing.'
              : 'This version could not be found. Try again or choose another saved version.');
            if (manual) offerManualHistoryLoad();
            return;
          }
          if (captured) validateCapturedVersion(context, value, { row: item });
          if (manual && (!matchesSavedRow(value, item) || contradictsKnownManualVersion(value))) {
            announce('Kareero could not verify this version. Your work is still here. Load the packet again or go back.');
            offerManualHistoryLoad();
            return;
          }
          if (manual) {
            excludedWording.clear();
            personalWording.clear();
            personalExcluded.clear();
          }
          showVersion(value, '', manual ? 'saved receipt' : 'opened version');
        });
      }
      const open = button(
        captured ? 'Open saved version ' + item.version : 'Open version ' + item.version + ' · ' + item.savedAt,
        () => {
          if (manual && !visibleManualPacket(open)) return;
          protectDraft(open, 'open version ' + item.version, readVersion);
        },
        choosing && index === 0,
      );
      if (manual) {
        open.setAttribute('data-packet-open-version', '');
        if (retainedManualDraft) open.setAttribute('aria-disabled', 'true');
      }
      row.append(open);
      if (captured) {
        open.setAttribute('data-packet-saved-version', '');
        const date = el('time', item.savedAt);
        date.dateTime = item.savedAt;
        const caption = el('div');
        caption.className = 'packet-version-caption';
        const savedDate = el('p', index === 0 ? 'Latest · ' : 'Saved · ');
        savedDate.id = 'application-packet-saved-date-' + ++nextPacketLabel;
        savedDate.append(date);
        caption.append(savedDate);
        const descriptions = [savedDate.id];
        if (item.version === selected) {
          const marker = el('p', 'Selected in Agent · Version ' + selected);
          marker.className = 'packet-version-selection';
          marker.id = 'application-packet-selected-version-' + ++nextPacketLabel;
          caption.append(marker);
          descriptions.push(marker.id);
        }
        open.setAttribute('aria-describedby', descriptions.join(' '));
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
    if (entry?.origin === 'goal') return capturedListing(
      entry.goalTitle ?? scope.goalId, entry.listing.payload.title, entry.listing,
    );
    const part = el('header');
    part.className = 'packet-listing';
    const vacancy = entry?.origin === 'agent' ? entry.vacancy : undefined;
    part.append(el('p', (entry?.goalTitle ?? scope.goalId) + ' · Browser'));
    if (vacancy) part.append(el('h3', vacancy.title), el('p', 'Captured ' + vacancy.observedAt));
    part.append(el('p', 'Receipt ' + scope.vacancyId.split(':')[1]));
    return part;
  }
  function listing(evidence: EvidenceSource) {
    return capturedListing(evidence.goalTitle, evidence.listingTitle, evidence.browserObservation!);
  }
  function capturedListing(goalTitle: string, listingTitle: string, capture: NonNullable<EvidenceSource['browserObservation']>) {
    const part = el('header');
    part.className = 'packet-listing';
    const time = el('time', 'Captured ' + capture.payload.observedAt);
    time.dateTime = capture.payload.observedAt;
    const employer = capture.payload.employer;
    const byline = el('p');
    byline.append(time);
    const receipt = el('p', 'Receipt ');
    receipt.append(el('span', capture.commitReceiptId));
    const details = el('details');
    details.append(el('summary', 'Original listing'), el('p', capture.payload.source.originalUrl));
    if (capture.payload.excerpt) details.append(el('p', capture.payload.excerpt));
    part.append(el('p', goalTitle + ' · Browser'), el('h3', listingTitle));
    if (employer) part.append(el('p', employer));
    part.append(byline, receipt, details);
    return part;
  }
  function confirmedCopyView(panel: HTMLElement, value: Saved, operation: Operation, distinguishVersion: boolean) {
    const heading = el('h3', manualSavedPrefix(value) + 'Saved copy');
    const time = el('p', 'Saved ' + value.savedAt + ' · evidence reviewed ' + value.reviewed.reviewedAt);
    const ownsView = () => confirmedPendingCopy === value && pending === operation && !unreadable &&
      visibleManualPacket(heading);
    const current = () => ownsView() && recovery?.matches(operation) === true;
    panel.append(
      heading, time,
      exact(value.reviewed, true, current, distinguishVersion ? value.version : undefined),
      button('Check this save', () => { if (ownsView()) check(operation); }, true),
      button(distinguishVersion ? 'Export Word documents · Version ' + value.version : 'Export Word documents', () => {
        if (!ownsView()) return;
        if (!stillCurrent(operation)) {
          draw(true);
          return;
        }
        void action('export', () => api.export(scope, value.operation.operationId), paths => {
          announce('Files saved on this device. CV: ' + paths.cv + ' · Cover letter: ' + paths.letter);
        });
      }),
    );
    return { heading, time, current };
  }

  function testPortal(value: Saved) {
    goalStateChanged();
    const child = mountApplicationSend(host, { ...scope, operationId: value.operation.operationId }, () => {
      if (application?.visit !== child) return;
      application = null;
      child();
      // The visit may have recorded an attempt.
      void waysToApply.get(value.operation.operationId)?.refresh();
      draw(true);
    }, undefined, goalOwner ? goalStateChanged : undefined);
    application = { visit: child, saved: value };
  }

  /** The ways which work for this saved version. */
  function ways(value: Saved) {
    const { operationId } = value.operation;
    let shown = waysToApply.get(operationId);
    if (!shown) {
      const links = packetPageLinks(host);
      // The Agent session has its own button, and typed listings are never sent.
      const gmail = useInSession || manual ? undefined
        : continueToGmail ? () => reviewWordAttachments(value)
        : links?.reviewWithGmail && ((opener: HTMLButtonElement) => {
          goalStateChanged();
          links.reviewWithGmail!({ ...scope, operationId }, opener);
        });
      shown = mountApplicationWays(doc, {
        packet: { kind: 'version', version: { ...scope, operationId } },
        adapter: api.ways,
        goalId: scope.goalId,
        links,
        gmail: gmail && { label: 'Review with Gmail', open: gmail },
        portal: manual ? undefined : { open: () => testPortal(value) },
      });
      waysToApply.set(operationId, shown);
    }
    return shown.element;
  }

  function savedView(panel: HTMLElement, value: Saved) {
    const current = !manual && (!captured || (!!context && currentCapturedVersion(context, value)));
    const version = 'Version ' + value.version;
    const label = !context ? 'Recovered copy' : value.version === context.history[0]?.version ? 'Latest saved' : 'Earlier copy';
    const heading = el('h3', manual ? manualSavedPrefix(value) + manualSavedLabel(value)
      : captured ? 'CV and letter · ' + version + ' · ' + label : version);
    if (manual) manualSavedHeading = heading;
    const time = el('p', 'Saved ' + value.savedAt + ' · evidence reviewed ' + value.reviewed.reviewedAt);
    panel.append(heading, time);
    if (retainedManualDraft && !pending && !unreadable) {
      const reminder = el('p', retainedDraftNotice);
      reminder.id = 'packet-retained-draft-' + ++nextPacketLabel;
      const resume = button('Resume my draft', () => resumeManualDraft(resume, value));
      resume.setAttribute('aria-describedby', reminder.id);
      resume.setAttribute('data-packet-resume-draft', '');
      panel.append(reminder, resume);
    }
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
    panel.append(exact(value.reviewed, localListing, undefined, undefined, captured ? version + ' · ' + label : undefined));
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
    if (current && useInSession) panel.append(button('Use this version in agent session', () => {
      if (isPacketOperation(value.operation, scope)) useInSession(value);
    }));
    if (current || manual) panel.append(ways(value));
    if (!captured && !retainedManualDraft) panel.append(reviseButton);
    return { heading, time };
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
    let next: HTMLButtonElement | undefined;
    if (continueToGmail) {
      const opener = button('Continue to Gmail in Agent', () => {
        if (attachmentEffect || state === 'reading') return;
        const sequence = ++continuationSequence;
        const stillHere = () => mounted() && actions.contains(opener) &&
          !attachmentEffect && continuationSequence === sequence;
        if (stillHere()) continueToGmail(structuredClone(review), stillHere, opener);
      }, true);
      next = opener;
      opener.dataset.packetFocus = 'continue-to-gmail';
      decisions.append(opener);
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
  function admitDraftContext(current: PacketContext, facts: PacketContext['facts']) {
    return retainsKnownHistory(current.history, context?.history ?? []) &&
      !current.history.some((row, i) => i > 0 && current.history[i - 1].version <= row.version) &&
      new Set(current.facts.map(fact => fact.id)).size === current.facts.length &&
      facts.every(prior => current.facts.every(fact =>
        fact.id !== prior.id || fact.revision !== prior.revision || exactEvidence(fact, prior)));
  }
  function offerManualSaveStatus(copy: Saved) {
    const resume = host.querySelector<HTMLButtonElement>('[data-packet-resume-draft]');
    if (!resume || host.querySelector('[data-packet-read-save-status]')) return;
    const readStatus = button('Read save status again', () => {
      if (saved !== copy || !retainedManualDraft || pending || !recovery || !visibleManualPacket(readStatus)) return;
      const current = recovery.read();
      if (current === 'unreadable') {
        announce('The current save reference could not be verified. Your draft and saved copy are still here.');
        return;
      }
      if (current === null) {
        announce('There is no save waiting to be checked. You can resume your draft.');
        return;
      }
      pending = current;
      pendingDraftRevision = undefined;
      checkedAbsent = false;
      unreadable = false;
      notice = 'Check the current save to find out whether another copy was saved.';
      draw(true);
    });
    readStatus.setAttribute('data-packet-read-save-status', '');
    resume.after(readStatus);
  }
  function resumeManualDraft(control: HTMLButtonElement, copy: Saved) {
    const retained = retainedManualDraft;
    if (!retained || saved !== copy || !recovery || !visibleManualPacket(control)) return;
    const slotUnavailable = () => {
      if (recovery.read() === null) return false;
      announce('Another save needs checking before you can resume. Your draft and saved copy are still here.');
      offerManualSaveStatus(copy);
      return true;
    };
    if (slotUnavailable()) return;
    let slotChanged = false;
    const watchSlot = (event: StorageEvent) => { if (event.key === key || event.key === null) slotChanged = true; };
    const window = doc.defaultView;
    window?.addEventListener('storage', watchSlot, { signal: activationLifetime.signal });
    void action('resume', () => api.context(scope), current => {
      if (retainedManualDraft !== retained || saved !== copy || !visibleManualPacket(control) || slotUnavailable()) return;
      if (slotChanged) {
        announce('The save reference changed while loading. Try Resume my draft again.');
        return;
      }
      if (!admitDraftContext(current, retained.facts) || !current.history.some(row => matchesSavedRow(copy, row))) {
        announce('The current listing, facts or saved versions could not be verified. Your draft and saved copy are still here.');
        return;
      }
      context = current;
      verifiedManualHistory = current.history;
      retainedManualDraft = null;
      personalWording = retained.personal;
      notice = 'Your draft is ready to review against the current listing and facts.';
      correct(retained.draft, retained.facts);
      draw(true);
    }).finally(() => {
      window?.removeEventListener('storage', watchSlot);
      if (retainedManualDraft === retained && saved === copy && visibleManualPacket(control) && recovery.read() !== null)
        offerManualSaveStatus(copy);
    });
  }
  function manualSavedPrefix(value: Saved) {
    return 'CV and letter · Version ' + value.version + ' · ';
  }
  function manualSavedLabel(value: Saved) {
    const history = verifiedManualHistory;
    if (!history?.length || new Set(history.map(row => row.operationId)).size !== history.length ||
        history.some((row, i) => i > 0 && history[i - 1].version <= row.version) ||
        !history.some(row => matchesSavedRow(value, row))) return 'Saved copy';
    if (history[0].version > value.version) return 'Earlier copy';
    // A row inserted from a Save or Check receipt is not a current history read.
    return history === context?.history ? 'Latest saved' : 'Saved copy';
  }
  function contradictsKnownManualVersion(value: Saved) {
    const observed = observedManualVersions.get(value.operation.operationId);
    if (observed && !exactEvidence(observed, value)) return true;
    for (const prior of observedManualVersions.values()) {
      if (prior.version === value.version && prior.operation.operationId !== value.operation.operationId) return true;
    }
    return context?.history.some(row => (row.version === value.version || row.operationId === value.operation.operationId) &&
      !matchesSavedRow(value, row)) ?? false;
  }
  function updateManualSavedHeading() {
    cancelManualSavedHeading?.();
    cancelManualSavedHeading = undefined;
    const value = saved, heading = manualSavedHeading;
    if (!value || !heading || !visibleManualPacket(heading)) return;
    const text = heading.firstChild;
    const prefix = manualSavedPrefix(value);
    if (!(text instanceof Text) || !text.data.startsWith(prefix) || text.data === prefix + manualSavedLabel(value)) return;
    cancelManualSavedHeading = updateUnselectedPacketText(heading, () => {
      if (!alive || saved !== value || manualSavedHeading !== heading ||
          heading.firstChild !== text || !visibleManualPacket(heading)) return;
      const label = manualSavedLabel(value);
      if (text.data !== prefix + label) text.replaceData(prefix.length, text.length - prefix.length, label);
    });
  }
  function draw(focus: boolean | 'saved receipt' = false) {
    if (!here()) return;
    if (confirmedPendingCopy && pending && !unreadable) stillCurrent(pending);
    goalStateChanged();
    cancelFeedback?.();
    closeAttachmentActions?.();
    confirmation = null;
    departureFrom = null;
    enteredTitleHeading = undefined;
    cancelManualSavedHeading?.();
    cancelManualSavedHeading = undefined;
    manualSavedHeading = undefined;
    const panel = el('section');
    panel.className = captured ? 'packet-editor captured-packet' : 'packet-editor';
    const heading = el('h2', attachmentReview ? 'Review Word attachments' : 'Application packet');
    heading.tabIndex = -1;
    if (manual) {
      heading.id = 'application-packet-heading-' + ++nextPacketLabel;
      panel.setAttribute('aria-labelledby', heading.id);
    }
    panel.append(heading);
    if (captured) {
      const evidence = context?.postings[0]?.source ?? saved?.reviewed.source;
      if (evidence) panel.append(listing(evidence));
      else if (unreadable || pending) panel.append(pendingCapture());
    }
    const message = el('p', statusText());
    message.setAttribute('role', 'status');
    panel.append(message);
    let receipt: (ReturnType<typeof savedView> & { current?: () => boolean }) | undefined;
    const keptCopy = !!saved && !!retainedManualDraft;
    if (manual && !keptCopy && (unreadable || (!confirmedPendingCopy && (pending || freshReviewReason || (!context && !saved))))) {
      const entry = api.enteredJob;
      if (entry && entry.listing.goalId === scope.goalId && 'manual:' + entry.listing.listingId === scope.vacancyId) {
        enteredTitleHeading = el('h3', entry.listing.title);
        panel.append(enteredTitleHeading);
        if (entry.goalTitle) panel.append(el('p', entry.goalTitle));
        panel.append(el('p', 'Entered manually · Listing ID ' + entry.listing.listingId));
      }
    }
    if (freshReviewReason && !pending && !unreadable) {
      panel.append(button('Load packet', () => void reloadManualReview()));
    } else if (!context && !saved && (!recovery || (!pending && !unreadable))) {
      const loadButton = button('Load packet', load);
      if (manual) loadButton.classList.add('manual-history-load');
      panel.append(loadButton);
    } else if (unreadable) {
      panel.append(button('Read save status again', open, true));
      if (preview) panel.append(exact(preview.reviewed, captured));
      if (saved && keptCopy) savedView(panel, saved);
    } else if (confirmedPendingCopy && pending) {
      const kept = saved && keptCopy && saved.version !== confirmedPendingCopy.version &&
        saved.operation.operationId !== confirmedPendingCopy.operation.operationId ? saved : null;
      receipt = confirmedCopyView(panel, confirmedPendingCopy, pending, kept !== null);
      if (kept) {
        const earlier = el('section');
        earlier.append(el('h3', manualSavedPrefix(kept) + manualSavedLabel(kept)),
          el('p', 'Saved ' + kept.savedAt + ' · evidence reviewed ' + kept.reviewed.reviewedAt),
          exact(kept.reviewed, true, () => saved === kept && visibleManualPacket(earlier), kept.version));
        panel.append(earlier);
      }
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
      if (preview) panel.append(exact(preview.reviewed, false));
      if (saved && keptCopy) savedView(panel, saved);
    } else if (attachmentReview) {
      attachmentsView(panel, attachmentReview);
    } else if (saved) {
      receipt = savedView(panel, saved);
    } else if (preview?.operation) {
      const op = preview.operation;
      const saveButton = button('Save reviewed version', () => save(op, false, captured ? saveButton : undefined), true);
      panel.append(el('h3', 'Review both documents'), exact(preview.reviewed));
      if (localListing) saveButton.setAttribute('data-packet-review-save', '');
      if (captured) {
        const feedback = el('div');
        feedback.className = 'packet-review-feedback';
        const space = el('span', [progress.save, storageWarning].filter(Boolean).join(' '));
        space.setAttribute('aria-hidden', 'true');
        feedback.append(space, message);
        panel.append(feedback);
      }
      panel.append(saveButton, button('Return to editing', () => {
        preview = null;
        notice = '';
        draw(true);
      }));
    } else if (!choosing) editor(panel);
    if (excludedWording.size) panel.append(excludedWordingSection());
    if (context && !pending && !unreadable && !freshReviewReason && !attachmentReview && (context.history.length || captured && choosing)) panel.append(historyPanel());
    const backButton = button('Back to listing', () => requestBack(backButton), false, true);
    backButton.setAttribute('data-packet-back', '');
    panel.append(backButton);
    if (focus === 'saved receipt' && receipt) {
      receipt.heading.tabIndex = -1;
      receipt.heading.classList.add('packet-saved-receipt-heading');
    }
    host.replaceChildren(panel);
    if (focus === 'saved receipt' && receipt) {
      const { heading: resultHeading, time, current } = receipt;
      const isCurrent = () => alive && resultHeading.isConnected && host.contains(resultHeading) &&
        (!manual || (visibleManualPacket(resultHeading) && !readingPacket())) && (!current || current());
      if (!isCurrent()) return;
      if (manual) focusWithoutMovingReadingPosition(resultHeading);
      else resultHeading.focus({ preventScroll: true });
      if (isCurrent() && doc.activeElement === resultHeading) revealWorkspaceControl(resultHeading, time);
    } else if (focus === true && !preserveFocus) {
      // Saving replaces the review at its bottom with the pending heading.
      // Settle our own reveal before the visit starts tracking later scrolling.
      if (pending || localListing) focusInContext(heading);
      else heading.focus();
    }
  }
  function manualHistoryCanOpen() {
    if (recovery?.read() === null) return true;
    announce('Check the save status for this listing. Load the packet again to continue.');
    offerManualHistoryLoad();
    return false;
  }
  function offerManualHistoryLoad() {
    verifiedManualHistory = undefined;
    updateManualSavedHeading();
    const panel = host.querySelector<HTMLElement>('.packet-editor');
    const back = panel?.querySelector('[data-packet-back]');
    if (!back || panel?.querySelector('.manual-history-load')) return;
    const retry = button('Load packet', load);
    retry.classList.add('manual-history-load');
    back.before(retry);
  }

  async function loadManualHistory() {
    const panel = host.querySelector<HTMLElement>('.packet-editor');
    const back = panel?.querySelector<HTMLElement>('[data-packet-back]');
    if (!panel || !back || !recovery || busy) return;
    const currentPanel = panel;
    let departed = false;
    const clearBusy = () => {
      currentPanel.removeAttribute('aria-busy');
      if (manualHistoryBusyPanel === currentPanel) manualHistoryBusyPanel = undefined;
    };
    function inspect(records: MutationRecord[]) {
      for (const record of records) {
        if (record.type === 'attributes' && (record.target as Element).contains(currentPanel) &&
            (record.attributeName !== 'aria-hidden' || record.oldValue === 'true' ||
             (record.target as Element).getAttribute('aria-hidden') === 'true') ||
            [...record.removedNodes].some(node => node.contains(currentPanel))) departed = true;
      }
      if (departed) clearBusy();
    }
    const owner = new MutationObserver(inspect);
    const visibility = () => {
      if (!doc.hidden) return;
      departed = true;
      clearBusy();
    };
    const owns = () => {
      inspect(owner.takeRecords());
      return !departed && here() && !doc.hidden && host.firstElementChild === currentPanel
        && !currentPanel.closest('[hidden], [inert], [aria-hidden="true"]');
    };
    const retireLoad = () => {
      const control = currentPanel.querySelector<HTMLButtonElement>('.manual-history-load');
      if (!control) return;
      if (doc.activeElement === control) {
        control.setAttribute('aria-disabled', 'true');
        control.addEventListener('blur', () => control.remove(), { once: true });
      } else control.remove();
    };
    const admit = () => {
      if (!owns()) return false;
      const slot = recovery.read();
      if (slot === null) return true;
      retainDifferentDraft(slot === 'unreadable' ? undefined : slot);
      if (retainedManualDraft) preview = null;
      pending = slot === 'unreadable' ? null : slot;
      pendingDraftRevision = undefined;
      goalStateChanged();
      unreadable = slot === 'unreadable';
      let restoreBackFocus = false;
      if (departureFrom === back && confirmation && currentPanel.contains(confirmation)) {
        restoreBackFocus = confirmation.contains(doc.activeElement);
        confirmation.remove();
        confirmation = departureFrom = null;
      }
      for (const control of currentPanel.querySelectorAll('button:not([data-packet-back])'))
        control.setAttribute('aria-disabled', 'true');
      for (const control of currentPanel.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>('input, textarea, select')) {
        if (control instanceof HTMLTextAreaElement || (control instanceof HTMLInputElement && control.type !== 'checkbox'))
          control.readOnly = true;
        else control.disabled = true;
      }
      retireLoad();
      announce(unreadable
        ? 'Another save needs checking. Read the save status again for this listing.'
        : 'Check the previous save to find out whether your documents were saved.');
      back.before(slot === 'unreadable'
        ? button('Read save status again', open, true, true)
        : button('Check this save', () => check(slot), true, true));
      if (restoreBackFocus && doc.activeElement === doc.body && owns() && visibleManualPacket(back))
        focusWithoutMovingReadingPosition(back);
      return false;
    };
    if (!admit()) return;
    owner.observe(doc.documentElement, {
      subtree: true, childList: true, attributes: true, attributeOldValue: true,
      attributeFilter: ['hidden', 'inert', 'aria-hidden'],
    });
    doc.addEventListener('visibilitychange', visibility);
    busy = true;
    manualHistoryBusyPanel = currentPanel;
    currentPanel.setAttribute('aria-busy', 'true');
    announce(progress.load);
    try {
      const current = await loadContext();
      if (!admit()) return;
      const history = currentPanel.querySelector<HTMLElement>('.packet-history');
      const known = context?.history ?? [];
      if (!retainsKnownHistory(current.history, known)) {
        announce('The saved versions could not be verified. Load the packet again or go back.');
        return;
      }
      const changedHistory = known.length !== current.history.length ||
        known.some((row, index) => row.version !== current.history[index].version);
      if (history && changedHistory && (history.contains(doc.activeElement) ||
          Array.from({ length: doc.getSelection()?.rangeCount ?? 0 }, (_, i) =>
            doc.getSelection()!.getRangeAt(i)).some(range => !range.collapsed && range.intersectsNode(history)))) {
        announce('Saved versions changed while you were reading. Load the packet again when you are ready.');
        return;
      }

      const initial = !context;
      // The form's displayed evidence and callbacks belong to its original
      // context. A passive history refresh only advances the version catalogue.
      context = initial ? current : { ...context, history: current.history };
      verifiedManualHistory = current.history;
      updateManualSavedHeading();
      if (initial) {
        draft = blank(current);
        const content = doc.createDocumentFragment();
        if (current.history.length) content.append(historyPanel());
        editor(currentPanel, content);
        if (doc.activeElement === back || readingPacket()) currentPanel.append(content);
        else back.before(content);
      } else if (changedHistory) {
        const next = current.history.length ? historyPanel() : null;
        if (history && next) history.replaceWith(next);
        else if (history) history.remove();
        else if (next) {
          if (doc.activeElement === back || readingPacket()) currentPanel.append(next);
          else back.before(next);
        }
      }
      retireLoad();
      announce('');
    } catch {
      if (admit()) announce('The listing or saved versions could not be verified. Load the packet again or go back.');
    } finally {
      owner.disconnect();
      doc.removeEventListener('visibilitychange', visibility);
      busy = false;
      clearBusy();
    }
  }

  async function load() {
    if (manual) {
      void loadManualHistory();
      return;
    }
    let loaded: PacketContext | undefined;
    await action('load', loadContext, current => {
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
      showVersion(value, '', 'attachment handback');
    });
  }
  function retire() {
    if (!alive) return;
    alive = false;
    personalWording.clear();
    personalExcluded.clear();
    retainedManualDraft = null;
    excludedWording.clear();
    cancelGoalChoice?.();
    goalRegistration?.dispose();
    observedManualVersions.clear();
    for (const shown of waysToApply.values()) shown.dispose();
    waysToApply.clear();
    cancelManualSavedHeading?.();
    cancelManualSavedHeading = undefined;
    checkedAbsent = false;
    continuationSequence++;
    activationLifetime.abort();
    confirmation?.remove();
    confirmation = departureFrom = null;
    manualHistoryBusyPanel?.removeAttribute('aria-busy');
    manualHistoryBusyPanel = undefined;
    cancelFeedback?.();
    closeAttachmentActions?.();
    visit?.stop();
    host.removeAttribute('aria-busy');
    closeFact?.();
    closeFact = null;
    application?.visit();
    application = null;
  }
  exposePersonalWording?.(takePersonalWording);
  open();
  return { requestBack, interruptGoalDeparture: goalStateChanged, dispose: retire };
}
