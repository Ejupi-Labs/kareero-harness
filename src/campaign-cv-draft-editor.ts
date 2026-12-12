import type { MaterialReview } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import { captureDocumentScroll, documentRecoveryFeedback, focusDocumentRecovery, watchDocumentRecoveryFocus } from './document-recovery-feedback';
import {
  exactOperation, sameValue, sameOrder, sameGroups, validDraftView, validOrderCheck, validOrderPage, validOrderSave,
  type DraftView, type CvDraftService, type ExportReceipt, type ExportReference, type FactReference, type OrderAdvisory,
  type OrderIntent, type OrderRequest, type OrderRevision, type OrderSave,
} from './campaign-cv-draft';

type Options = {
  initial: DraftView;
  focusOnMount?: boolean;
  service: CvDraftService;
  onBack: () => void;
  makeId: () => string;
  announce?: (text: string) => void;
  reviewIsValid: (value: MaterialReview) => boolean;
  documentIsValid: (value: SavedDocument, review: MaterialReview) => boolean;
};

export function mountCampaignCvDraft(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument, service = options.service, binding = options.initial.binding;
  let mountedSection: HTMLElement | null = null;
  let view = options.initial, order = [...view.head.order];
  let retainedSaves = [...view.requests.saves], nextSave = view.requests.nextBefore;
  let savesOpen = false, readingSaves = false, savesGeneration = 0;
  let pending: { request: OrderRequest; digest?: string } | null = null;
  const last = retainedSaves[0];
  if (last?.outcome.state === 'pending') {
    pending = { request: last.request, digest: last.payloadDigest };
    order = [...last.request.order];
  }
  let moves: { order: FactReference[]; id: string }[] = [];
  let advisory: OrderAdvisory | null = null;
  let busy = false, disposed = false, confirming = false, refreshRequired = false;
  let checkingFromContinue = false;
  let unsettledHeadReceipt: OrderRevision | null = null;
  let operationMessage = 0, pageMessage = '';
  let fileReview: MaterialReview | null = null, filePending: ExportReference | null = null;
  let checkedReceipt = last && last.outcome.state !== 'pending' ? last : null;
  let savedFile: SavedDocument | null = view.review.document;
  let confirmedFile: ExportReceipt | null = null;
  const terminalSaves = new Map<string, OrderSave>();
  let message = pending ? 'An order save is unconfirmed. Check this save to recover its result.' : '';
  const say = (text: string) => {
    operationMessage++;
    message = text;
    pageMessage = '';
    options.announce?.(text);
  };
  const focused = () => doc.activeElement instanceof HTMLElement && mountedSection?.contains(doc.activeElement)
    ? doc.activeElement.dataset.cvFocus : undefined;
  const brief = (text: string) => text.length > 88 ? `${text.slice(0, 85)}…` : text;
  const labels = view.review.draft.facts.map(fact => {
    const [first, ...later] = fact.contribution.split('\n').map(line => line.trim()).filter(Boolean);
    return { ...fact, primary: brief(first ?? 'Confirmed fact'), later: later.map(brief) };
  });
  const composed = labels.map(fact => {
    const similar = labels.filter(value => value.primary === fact.primary);
    if (similar.length === 1) return fact.primary;
    const differentPassage = fact.later.find(line => similar.every(other => other === fact || !other.later.includes(line)));
    if (differentPassage) return `${fact.primary} · ${differentPassage}`;
    const source = `${fact.source} · Revision ${fact.revision}`;
    if (similar.every(other => other === fact || source !== `${other.source} · Revision ${other.revision}`)) {
      return `${fact.primary} · ${source}`;
    }
    return fact.primary;
  });
  const collide = new Set(composed).size !== composed.length;
  const stableIds = collide ? labels.map(fact => fact.id).sort() : [];
  const labelFor = ({ id, revision }: FactReference) => {
    const index = labels.findIndex(fact => fact.id === id && fact.revision === revision);
    if (index < 0) return 'Confirmed fact';
    return collide ? `Section ${stableIds.indexOf(id) + 1} · ${composed[index]}` : composed[index];
  };
  const dirty = () => !sameOrder(order, view.head.order);
  const conflict = () => pending && advisory?.head && !exactOperation(advisory.head.operation, pending.request.parent) ? advisory.head : null;
  const selectedSave = () => pending?.request.requestId ?? checkedReceipt?.request.requestId;
  const selectingHeld = () => busy || confirming || !!filePending || (pending ? !pending.digest : dirty());

  function saveStatus(save: OrderSave) {
    switch (save.outcome.state) {
      case 'pending': return 'Pending order';
      case 'committed': return `Saved revision ${save.outcome.revision.ordinal}`;
      case 'unchanged': return `Order unchanged at revision ${save.outcome.revision.ordinal}`;
      case 'refused': return 'Order refused';
    }
  }

  function render(target?: string, onlyFrom?: string, initialFocus = false, recoveryFocus?: 'preserve' | 'reveal') {
    if (disposed || (mountedSection && mountedSection.parentElement !== host)) return;
    const scroll = recoveryFocus === 'preserve' ? captureDocumentScroll(doc) : undefined;
    const active = host.isConnected && doc.hasFocus();
    const old = active ? focused() : undefined;
    const focus = active && (initialFocus || old && (onlyFrom === undefined || old === onlyFrom)) ? target ?? old : old;
    const section = doc.createElement('section');
    section.className = 'profile campaign-cv-draft';
    const text = (tag: 'p' | 'small', value: string) => {
      const element = doc.createElement(tag); element.textContent = value; return element;
    };
    const heading = (tag: 'h1' | 'h2' | 'h3', title: string, key?: string) => {
      const element = doc.createElement(tag); element.textContent = title;
      if (key) { element.tabIndex = -1; element.dataset.cvFocus = key; }
      return element;
    };
    const button = (label: string, key: string, action: () => void, disabled = false, name?: string) => {
      const control = doc.createElement('button');
      control.type = 'button'; control.className = 'button button-secondary';
      control.textContent = label; control.dataset.cvFocus = key;
      if (disabled) control.setAttribute('aria-disabled', 'true');
      if (name) control.setAttribute('aria-label', name);
      control.onclick = () => {
        if (!disabled && !disposed && section.contains(control) && host.contains(section)) action();
      };
      return control;
    };
    const source = view.review.draft.source, publication = binding.scope.publication.identity;
    const goalTitle = 'goalTitle' in source && typeof source.goalTitle === 'string' ? source.goalTitle : source.goalId;
    section.append(heading('h1', 'Campaign CV draft', 'heading'),
      button('Back to document preparation', 'back', options.onBack), heading('h2', source.listingTitle, 'result'),
      text('p', `Goal ${goalTitle} · Opportunity ${publication.authority} / ${publication.tenant} / ${publication.postingId}`),
      text('p', `${refreshRequired ? 'Last known revision' : 'Revision'} ${view.head.ordinal} · ${view.head.author} · Saved ${new Date(view.head.savedAt).toLocaleString()}`));
    const status = text('p', message); status.hidden = !message;
    if (!options.announce) status.setAttribute('role', 'status');
    if (!filePending) {
      status.className = 'feedback';
      section.append(status);
    }
    if (refreshRequired) {
      const confirmed = unsettledHeadReceipt ? `Saved revision ${unsettledHeadReceipt.ordinal} confirmed. ` : '';
      section.append(text('p', `${confirmed}The current draft could not be refreshed.`),
        button('Refresh saved CV draft', 'refresh', () => void refreshHead('refresh'), busy));
    }

    for (const paragraph of view.review.draft.paragraphs) {
      if (paragraph.provenance.kind !== 'narrative') continue;
      const fixed = text('p', paragraph.text);
      fixed.className = 'profile-text';
      section.append(fixed, text('small', `Selected narrative · Version ${paragraph.provenance.fileVersionId}`));
    }
    section.append(heading('h2', 'Fact sections'));
    const groups = doc.createElement('ol'); groups.className = 'campaign-cv-sections';
    const editHeld = busy || !!pending || confirming || refreshRequired || !!filePending;
    order.forEach((reference, index) => {
      const fact = view.review.draft.facts.find(value => value.id === reference.id && value.revision === reference.revision);
      if (!fact) return;
      const item = doc.createElement('li'); item.className = 'profile-fact';
      const label = labelFor(fact);
      item.append(heading('h3', label, `section-${fact.id}`));
      for (const paragraph of view.review.draft.paragraphs) {
        const origin = paragraph.provenance;
        if (origin.kind === 'fact' && origin.id === fact.id && origin.revision === fact.revision) {
          const wording = text('p', paragraph.text); wording.className = 'profile-text'; item.append(wording);
        }
      }
      item.append(text('small', `Confirmed source · ${fact.source} · Revision ${fact.revision}`));
      const controls = doc.createElement('div'); controls.className = 'campaign-cv-actions';
      controls.append(
        button('Move up', `up-${fact.id}`, () => move(reference, -1), editHeld || index === 0, `Move up ${label}`),
        button('Move down', `down-${fact.id}`, () => move(reference, 1), editHeld || index === order.length - 1, `Move down ${label}`),
      );
      item.append(controls); groups.append(item);
    });
    section.append(groups);

    const actions = doc.createElement('div'); actions.className = 'campaign-cv-actions';
    actions.append(button('Undo move', 'undo', undo, editHeld || !moves.length),
      button('Save order', 'order-save', () => void start(order, view.head, { kind: 'reorder' }, 'order-save'), editHeld || !dirty()));
    if (view.previous && !confirming) actions.append(button('Restore previous order', 'restore', () => {
      confirming = true; render('confirm-restore');
    }, editHeld || dirty()));
    if (view.previous && confirming) {
      const previous = view.previous;
      actions.append(text('p', `Save the order from revision ${previous.ordinal} as a new revision.`),
        button('Confirm restore', 'confirm-restore', () => {
          confirming = false; void start(previous.order, view.head, { kind: 'restore', revision: previous.operation }, 'confirm-restore');
        }), button('Cancel restore', 'cancel-restore', () => { confirming = false; render('restore'); }));
    }
    section.append(actions);

    const changed = conflict();
    if (pending) {
      if (changed) {
        section.append(heading('h2', 'Current saved order', 'comparison'), summary(changed.order),
          heading('h2', 'Your unsaved order'), summary(pending.request.order));
      }
      const recovery = doc.createElement('div'); recovery.className = 'campaign-cv-actions';
      recovery.append(button('Check this save', 'order-check', () => void checkPending(), busy));
      if (checkingFromContinue) {
        recovery.append(button('Continue this save', 'continue', () => {}, true));
      } else if (advisory?.head && advisory.evidence === 'current') {
        if (changed) recovery.append(button('Reapply to current revision', 'reapply',
          () => void start(pending!.request.order, changed, { kind: 'reorder' }, 'reapply'), busy));
        else recovery.append(button('Continue this save', 'continue', () => void continueSave(), busy));
      }
      section.append(recovery);
    } else if (checkedReceipt) {
      section.append(button('Check this save', 'order-check', () => void checkTerminal(checkedReceipt!), busy));
    }

    if (retainedSaves.length || nextSave) {
      const saved = doc.createElement('section');
      saved.id = 'campaign-cv-retained-saves';
      const open = button(savesOpen ? 'Hide CV saves' : 'Review CV saves', 'show-saves', () => {
        savesOpen = !savesOpen;
        render();
      });
      open.setAttribute('aria-expanded', String(savesOpen));
      open.setAttribute('aria-controls', saved.id);
      saved.hidden = !savesOpen;
      saved.append(heading('h2', 'CV saves', 'saves-heading'));
      if (pageMessage) {
        const status = text('p', pageMessage);
        if (!options.announce) status.setAttribute('role', 'status');
        saved.append(status);
      }
      const list = doc.createElement('ol');
      for (const save of retainedSaves) {
        const row = doc.createElement('li');
        const id = save.request.requestId;
        const select = button('Select this save', `select-${id}`, () => selectSave(save), selectingHeld(),
          `Select this save · ${saveStatus(save)} · ${id.slice(-8)}`);
        const selected = id === selectedSave();
        select.setAttribute('aria-pressed', String(selected));
        row.append(text('p', `${saveStatus(save)} · ${id.slice(-8)}`), summary(save.request.order), select);
        list.append(row);
      }
      saved.append(list);
      if (nextSave) saved.append(button('More CV saves', 'more-saves', () => void readMoreSaves(), readingSaves || busy));
      section.append(open, saved);
    }

    const files = doc.createElement('section');
    files.append(heading('h2', 'CV file'));
    if (savedFile) files.append(text('p', `Saved file version ${savedFile.fileVersionId} · ${savedFile.filename}`));
    if (filePending) {
      files.append(documentRecoveryFeedback(status, button('Check this file save', 'file-check', () => void checkFile(), busy),
        'campaign-cv-file-recovery-status'));
    }
    else if (!savedFile && !dirty()) {
      if (!fileReview) files.append(button('Review CV file', 'present-file', () => void presentFile(), editHeld));
      else if (fileReview.state === 'reviewed') files.append(button('Save this document', 'save-file', () => void saveFile(), editHeld));
      else if (fileReview.state === 'save_pending') files.append(text('p', 'An earlier file save is unconfirmed. Its original receipt is available in document review history when confirmed.'));
    }
    section.append(files);
    host.replaceChildren(section);
    mountedSection = section;
    if (focus && section.isConnected) {
      const targets = Array.from(section.querySelectorAll<HTMLElement>('[data-cv-focus]'));
      const byKey = (key: string) => targets.find(node => node.dataset.cvFocus === key);
      const retainedFallback = focus.startsWith('select-') && savesOpen
        ? byKey('more-saves') ?? byKey('saves-heading') ?? byKey('order-check') ?? byKey('result') : undefined;
      const checkFallback = focus === 'order-check' ? byKey('result') : undefined;
      const control = byKey(focus) ?? retainedFallback ?? checkFallback;
      if (control && recoveryFocus) focusDocumentRecovery(control, recoveryFocus === 'reveal' && focus === 'file-check');
      else control?.focus();
    }
    scroll?.restore();
  }

  function summary(references: FactReference[]) {
    const list = doc.createElement('ol');
    for (const reference of references) {
      const item = doc.createElement('li'); item.textContent = labelFor(reference); list.append(item);
    }
    return list;
  }

  function matchesConfirmedSave(save: OrderSave) {
    const terminal = terminalSaves.get(save.request.requestId);
    return !terminal || (terminal.payloadDigest === save.payloadDigest && sameValue(terminal.request, save.request)
      && (save.outcome.state === 'pending' || sameValue(terminal.outcome, save.outcome)));
  }

  function reconcileSave(save: OrderSave) {
    const known = terminalSaves.get(save.request.requestId);
    if (known) return known;
    if (save.outcome.state !== 'pending') terminalSaves.set(save.request.requestId, save);
    return save;
  }

  retainedSaves = retainedSaves.map(reconcileSave);

  function selectSave(projection: OrderSave) {
    if (selectingHeld() || !matchesConfirmedSave(projection)) return;
    const save = reconcileSave(projection);
    advisory = null;
    if (save.outcome.state === 'pending') {
      pending = { request: save.request, digest: save.payloadDigest };
      checkedReceipt = null;
      order = [...save.request.order];
      say('Pending order selected. Check this save to recover its result.');
    } else {
      pending = null;
      checkedReceipt = save;
      order = [...view.head.order];
      say(`${saveStatus(save)}. Check this save to confirm its receipt.`);
    }
    render('order-check', `select-${save.request.requestId}`);
  }

  async function readMoreSaves() {
    if (!nextSave || readingSaves || busy) return;
    const before = nextSave, generation = savesGeneration, previousMessage = operationMessage;
    pageMessage = '';
    readingSaves = true;
    render();
    const response = await service.history({
      goalId: binding.scope.context.selection.goalId, review: view.root, before,
    });
    if (disposed || generation !== savesGeneration) return;
    readingSaves = false;
    const known = new Set(retainedSaves.map(save => save.request.requestId));
    if (!response.ok || !validOrderPage(response.value, binding.scope, binding) ||
        response.value.saves.some(save => known.has(save.request.requestId) || !matchesConfirmedSave(save))) {
      pageMessage = 'Older CV saves are unavailable. Try More CV saves again.';
      if (previousMessage === operationMessage) options.announce?.(pageMessage);
      render();
      return;
    }
    const page = response.value.saves.map(reconcileSave);
    const first = page[0];
    retainedSaves.push(...page);
    nextSave = response.value.nextBefore;
    if (previousMessage === operationMessage) {
      pageMessage = first ? 'Older CV saves are ready to review.' : 'There are no older CV saves.';
      options.announce?.(pageMessage);
    }
    render(first ? `select-${first.request.requestId}` : 'show-saves', 'more-saves');
  }

  function move(reference: FactReference, step: -1 | 1) {
    const index = order.findIndex(item => item.id === reference.id && item.revision === reference.revision);
    const destination = index + step, item = order[index];
    if (!item || pending || busy || destination < 0 || destination >= order.length) return;
    moves.push({ id: item.id, order: [...order] });
    [order[index], order[destination]] = [order[destination], order[index]];
    say(`${labelFor(item)} moved to position ${destination + 1} of ${order.length}.`);
    const operative = destination + step >= 0 && destination + step < order.length;
    render(operative ? `${step === -1 ? 'up' : 'down'}-${item.id}` : `section-${item.id}`);
  }

  function undo() {
    const prior = moves.pop();
    if (!prior) return;
    order = prior.order;
    say(dirty() ? 'Move undone.' : 'Saved order restored.');
    render(`section-${prior.id}`);
  }

  async function reload(minimum = unsettledHeadReceipt) {
    const result = await service.read(binding.scope.context, binding.draftId);
    if (disposed) return false;
    if (!result.ok || !result.value || !validDraftView(result.value, binding.scope.context, options.reviewIsValid, binding) ||
        !exactOperation(result.value.root, view.root) || result.value.head.ordinal < view.head.ordinal ||
        result.value.requests.saves.some(save => !matchesConfirmedSave(save)) ||
        (minimum && (result.value.head.ordinal < minimum.ordinal ||
          (result.value.head.ordinal === minimum.ordinal && !exactOperation(result.value.head.operation, minimum.operation))))) return false;
    unsettledHeadReceipt = null;
    view = result.value; order = [...view.head.order]; moves = [];
    retainedSaves = view.requests.saves.map(reconcileSave); nextSave = view.requests.nextBefore;
    savesGeneration++; readingSaves = false;
    fileReview = null; savedFile = view.review.document;
    return true;
  }

  async function refreshHead(origin: string) {
    if (busy) return;
    busy = true; render();
    const loaded = await reload();
    if (disposed) return;
    busy = false; refreshRequired = !loaded;
    say(loaded ? `Saved revision ${view.head.ordinal}.` : 'The saved draft is unavailable. Try refreshing again.');
    render(loaded ? 'result' : origin, origin);
  }

  async function settled(result: OrderSave, origin: string, keepCheck = false) {
    if (result.outcome.state === 'pending') return;
    reconcileSave(result);
    retainedSaves = retainedSaves.map(reconcileSave);
    if (result.outcome.state === 'refused') {
      pending = null; advisory = null; busy = false;
      checkedReceipt = keepCheck ? result : null;
      say('The order was refused. Review the saved draft and try again.');
      render(keepCheck ? 'order-check' : 'result', origin); return;
    }
    const outcome = result.outcome;
    // Keep Check mounted until the exact receipt and then the active head have been read.
    const loaded = await reload(outcome.revision);
    if (disposed) return;
    busy = false; refreshRequired = !loaded; advisory = null;
    if (!loaded) unsettledHeadReceipt = outcome.revision;
    pending = null;
    checkedReceipt = keepCheck ? result : null;
    const receipt = outcome.state === 'unchanged' ? 'Order unchanged.' : `Saved revision ${outcome.revision.ordinal}.`;
    say(loaded ? receipt : `${receipt} The current draft could not be refreshed. You can try refreshing again.`);
    render(keepCheck ? 'order-check' : 'result', origin);
  }

  async function checkTerminal(save: OrderSave) {
    if (busy) return;
    busy = true; say('Checking the saved order…'); render();
    const response = await service.check({ binding, requestId: save.request.requestId });
    if (disposed) return;
    busy = false;
    const result = response.ok && validOrderCheck(response.value, save.request, save.payloadDigest) ? response.value : null;
    say(sameValue(result?.save?.outcome, save.outcome) ? `${saveStatus(save)}.`
      : result?.observation === 'unobserved' ? 'No record was found for this exact save. Check again.'
        : 'The recorded result could not be read. Check this save again.');
    render();
  }

  async function start(next: FactReference[], parent: OrderRevision, intent: OrderIntent, origin: string) {
    if (busy || (pending && origin !== 'reapply') || !sameGroups(parent.order, next)) return;
    const request = { binding, requestId: options.makeId(), parent: parent.operation, order: [...next], intent };
    pending = { request }; advisory = null; order = [...next]; checkedReceipt = null; busy = true;
    const recoveryFocus = origin === 'confirm-restore' || origin === 'reapply' ? 'order-check' : origin;
    say('Saving order…'); render(recoveryFocus, origin);
    const result = await service.stage(request);
    if (disposed) return;
    if (!result.ok || !validOrderSave(result.value, binding, request)) {
      busy = false; say('The order save is unconfirmed. Check this save before continuing.');
      render('order-check', recoveryFocus); return;
    }
    pending.digest = result.value.payloadDigest;
    if (result.value.outcome.state !== 'pending') { await settled(result.value, recoveryFocus); return; }
    await submit(request, result.value.payloadDigest, recoveryFocus);
  }

  async function submit(request: OrderRequest, digest: string, origin: string) {
    const result = await service.save({ binding, requestId: request.requestId, payloadDigest: digest });
    if (disposed) return;
    if (result.ok && validOrderSave(result.value, binding, request, digest) && result.value.outcome.state !== 'pending') {
      await settled(result.value, origin); return;
    }
    busy = false;
    if (!result.ok && result.reason === 'stale_parent') { await checkPending(origin); return; }
    advisory = null;
    say(!result.ok && result.reason === 'stale_evidence'
      ? 'Source evidence changed. Your intended order is retained.' : 'The order save is unconfirmed. Check this save before continuing.');
    render('order-check', origin);
  }

  async function checkPending(origin = 'order-check') {
    if (!pending || busy) return;
    const operation = pending;
    busy = true; advisory = null; checkingFromContinue = origin === 'continue';
    say('Checking the saved order…'); render();
    const result = await service.check({ binding, requestId: operation.request.requestId });
    if (disposed) return;
    busy = false; checkingFromContinue = false;
    const checked = result.ok && validOrderCheck(result.value, operation.request, operation.digest) ? result.value : null;
    if (checked?.save) {
      const observed = checked.save;
      if (observed.outcome.state !== 'pending') {
        busy = true; await settled(observed, origin, origin === 'order-check'); return;
      }
      pending.digest = observed.payloadDigest;
      advisory = checked.advisory;
      if (conflict()) {
        const evidence = advisory?.evidence === 'current' ? 'Source evidence is current. You can reapply your order.'
          : advisory?.evidence === 'stale_evidence' ? 'Source evidence changed. Review the source before reapplying.'
          : 'Current evidence is unavailable. Check this save again.';
        say(`The saved order changed. Compare both orders. ${evidence}`);
      }
      else if (advisory?.head && advisory.evidence === 'current') say('This save is pending. You can continue it.');
      else if (advisory?.evidence === 'stale_evidence') say('Source evidence changed. Your intended order is retained.');
      else say('Current evidence is unavailable. Your intended order is retained.');
    } else say(checked?.observation === 'unobserved' ? 'No record was found for this exact save. Your intended order is retained. Check again.'
      : 'This save could not be read. Your intended order is retained. Check again.');
    render(origin === 'order-check' ? origin : conflict() ? 'comparison' : 'order-check', origin);
  }

  async function continueSave() {
    if (!pending?.digest || busy || advisory?.evidence !== 'current' || !advisory.head ||
        !exactOperation(advisory.head.operation, pending.request.parent)) return;
    busy = true; say('Continuing this save…'); render();
    await submit(pending.request, pending.digest, 'continue');
  }

  const exportReference = (): ExportReference => ({ binding, revision: view.head.operation });
  const exactExport = (value: ExportReference | null, expected: ExportReference) =>
    !!value && sameValue(value.binding, expected.binding) && exactOperation(value.revision, expected.revision);

  async function presentFile() {
    if (busy || pending || dirty()) return;
    const input = exportReference(); busy = true; say('Reviewing the retained CV file…'); render();
    const result = await service.presentFile(input);
    if (disposed) return;
    busy = false;
    if (result.ok && exactExport(result.value, input) && options.reviewIsValid(result.value.review) &&
        exactOperation(result.value.review.operation, input.revision) && result.value.review.contentDigest === view.review.contentDigest &&
        sameValue(result.value.review.draft, view.review.draft)) {
      fileReview = result.value.review;
      savedFile = fileReview.document;
      say('Reviewed the retained CV file for this revision.');
      render(savedFile ? 'result' : 'save-file', 'present-file');
    } else { say('This CV file could not be reviewed. Refresh the draft if its revision changed.'); render(); }
  }

  async function saveFile() {
    if (busy || pending || dirty() || fileReview?.state !== 'reviewed') return;
    const input = exportReference(); filePending = input; busy = true;
    say('Saving the CV file…'); render('file-check', 'save-file', false, 'preserve');
    const ownsRecoveryFocus = watchDocumentRecoveryFocus(host, '[data-cv-focus="file-check"]');
    const result = await service.saveFile(input);
    if (disposed) return;
    busy = false;
    if (result.ok && exactExport(result.value, input) && result.value.origin?.kind === 'generated' &&
        exactOperation(result.value.origin.review, input.revision) && options.documentIsValid(result.value.document, view.review)) {
      confirmedFile = structuredClone(result.value);
      savedFile = confirmedFile.document; filePending = null; say('CV file saved on this device.');
      render('result', 'file-check', false, ownsRecoveryFocus.unchanged() ? undefined : 'preserve');
    } else {
      say('This file save is unconfirmed. Check this file save for its receipt.');
      render(undefined, undefined, false, ownsRecoveryFocus.unchanged() ? 'reveal' : 'preserve');
    }
  }

  async function checkFile() {
    if (busy || !filePending) return;
    const input = filePending; busy = true; render(undefined, undefined, false, 'preserve');
    const ownsRecoveryFocus = watchDocumentRecoveryFocus(host, '[data-cv-focus="file-check"]');
    const result = await service.checkFile(input);
    if (disposed) return;
    busy = false;
    if (result.ok && exactExport(result.value, input) && result.value.origin?.kind === 'generated' &&
        exactOperation(result.value.origin.review, input.revision) && result.value.document && options.documentIsValid(result.value.document, view.review)) {
      confirmedFile = structuredClone({ ...result.value, document: result.value.document, origin: result.value.origin });
      savedFile = confirmedFile.document; filePending = null; say('CV file saved on this device.');
      render('result', 'file-check', false, ownsRecoveryFocus.unchanged() ? undefined : 'preserve');
    } else {
      say('This file save is unconfirmed. You can check it again.');
      render(undefined, undefined, false, ownsRecoveryFocus.unchanged() ? 'reveal' : 'preserve');
    }
  }

  render('heading', undefined, options.focusOnMount !== false);
  return {
    confirmedFileReceipt() {
      return !disposed && exactExport(confirmedFile, exportReference()) ? structuredClone(confirmedFile) : null;
    },
    dispose() { disposed = true; },
  };
}
