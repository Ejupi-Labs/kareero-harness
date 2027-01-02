import { escapeHtml, stillBusy } from './workspace-controls';
import { captureDocumentScroll } from './document-recovery-feedback';
import { verifiedOpeningActivationKey } from './verified-openings';
import { focusWorkspaceControl } from './workspace-focus';
import { mountCompanyPriorities } from './company-priorities';
import type { createCompanyPrioritiesNative } from './company-priorities-native';
import { mountOpenApplication } from './open-application';
import type { OpenApplicationIntent, OpenApplicationNative } from './open-application-native';
import { mountSavedEmployerExclusion, type SavedEmployerExclusionPort } from './excluded-employers';
import { mountPrivateExperience, type PrivateExperiencePort } from './private-experience';
import { isStoppedShelf, stoppedFollowedCompanies, type ReadShelf } from './followed-companies-stopped';
import {
  companyText, officialPageUrl, type CompanyDetails, type CompanyFollowResult,
  type CompanyReview, type CompanyShelf, type CompanySource, type CompanySourceCheck,
  type CompanySourceWebsite, type CompanySummary, type FollowedCompaniesNative, type StoppedShelf,
} from './native-followed-companies';

const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeZone: 'UTC' });
const statusCopy: Record<CompanyDetails['checkStatus'], string> = {
  confirmed: 'Original source confirmed.',
  unchanged: 'The official source was unchanged at its last check.',
  changed: 'The official source has changed since you followed this company.',
  unavailable: 'Could not verify the official page.',
  wrong_publisher: 'Could not confirm the same publisher.',
};

const sourceCheckCopy: Record<CompanySourceCheck['status'], string> = {
  unchanged: 'Official source unchanged for',
  changed: 'Official source changed for',
  unavailable: 'Could not verify the official page for',
  wrong_publisher: 'Could not confirm the same publisher for',
  unconfirmed: 'The official source check is unconfirmed for',
};

const websiteCopy: Record<CompanySourceWebsite['status'], string> = {
  handed_off: 'Handed the page to your default browser.',
  browser_error: 'Could not open your default browser.',
  stale: 'Saved page selection is out of date.',
  unconfirmed: 'The browser handoff is unconfirmed.',
};

function companyButton(label: string, action: string, primary = false, extra = '') {
  return `<button type="button" class="button button-${primary ? 'primary' : 'secondary'}" data-company-action="${action}" ${extra}>${escapeHtml(label)}</button>`;
}

function companyLabel(company: Omit<CompanySummary, 'company'>) {
  return `${escapeHtml(company.officialDomain)}${company.qualifier ? ` · ${escapeHtml(company.qualifier)}` : ''}`;
}

function companyIdentity(company: Omit<CompanySummary, 'company'>) {
  return [company.name, company.officialDomain, company.qualifier].filter(Boolean).join(' · ');
}

/** Text which was typed for one follow and is not saved, or not confirmed. */
type TypedFollow = { reason?: string; address?: string };

const typed = (value: string) => value.trim() ? value : undefined;

/** The question before typed text is cleared, with the button which clears it. */
function clearing({ reason, address }: TypedFollow) {
  return {
    copy: !address ? 'Your reason for following will be cleared.'
      : reason ? 'Your reason for following and the page address you typed will be cleared.'
        : 'The page address you typed will be cleared.',
    discard: reason ? 'Discard reason' : 'Discard address',
  };
}

function sameLabel(a: Omit<CompanySummary, 'company'>, b: Omit<CompanySummary, 'company'>) {
  return a.name === b.name && a.officialDomain === b.officialDomain && a.qualifier === b.qualifier;
}

function currentPage(source: CompanySource, website: { identity: string; status: CompanyDetails['checkStatus'] }) {
  const page = `<span id="company-current-page" tabindex="-1">${escapeHtml(source.sourceUrl)}</span>`;
  if (website.status === 'wrong_publisher') {
    return `${page}<p class="hint">Opening is unavailable because the publisher could not be confirmed.</p>`;
  }
  const descriptions = 'company-current-page company-source-observed company-website-hint'
    + (website.status === 'unavailable' ? ' company-source-disposition' : '');
  return `<div class="company-page-action">${page}
    ${companyButton('Open source website', 'open-source', false,
      `aria-label="Open source website · ${escapeHtml(website.identity)}" aria-describedby="${descriptions}"`)}
  </div>
  <p id="company-website-hint" class="hint">Opens this page in your default browser. The website may have changed.</p>
  <p data-company-website-note class="company-website-notice" role="status" aria-live="polite" aria-atomic="true"></p>
  ${companyButton('Read saved evidence', 'read-website', false, 'hidden')}`;
}

function sourceEvidence(source: CompanySource, title: string, preview = false,
  website?: { identity: string; status: CompanyDetails['checkStatus'] }, heading: 'h3' | 'h5' | 'h6' = 'h3') {
  const { channel } = source;
  const observed = new Date(source.observedAt * 1000);
  return `<section class="company-evidence">
    <${heading}>${escapeHtml(title)}</${heading}>
    <dl class="company-source-facts">
      <div><dt>Publisher</dt><dd>${escapeHtml(source.publisher)}</dd></div>
      <div><dt>Observed</dt><dd${website ? ' id="company-source-observed"' : ''}><time datetime="${escapeHtml(observed.toISOString())}">${escapeHtml(dateFormat.format(observed))}</time></dd></div>
      ${source.publisherDate ? `<div><dt>Publication date</dt><dd>${escapeHtml(source.publisherDate)}</dd></div>` : ''}
      <div><dt>Page</dt><dd>${website ? currentPage(source, website) : escapeHtml(source.sourceUrl)}</dd></div>
      ${source.finalUrl !== source.sourceUrl ? `<div><dt>Final page</dt><dd>${escapeHtml(source.finalUrl)}</dd></div>` : ''}
    </dl>
    <blockquote>${escapeHtml(source.excerpt)}</blockquote>
    ${channel ? `<details class="company-disclosure"${preview ? ' open' : ''}>
      <summary>${preview ? 'View application instructions' : 'View saved application instructions'}</summary>
      <dl class="company-source-facts">
        <div><dt>Destination</dt><dd>${escapeHtml(channel.destination)}</dd></div>
        <div><dt>Applies to</dt><dd>${escapeHtml(channel.scope)}</dd></div>
      </dl>
      <p class="company-exact-text">${escapeHtml(channel.instructions)}</p>
      ${channel.excerpt !== channel.instructions ? `<blockquote>${escapeHtml(channel.excerpt)}</blockquote>` : ''}
    </details>` : '<p class="company-channel-unknown">Application channel unknown</p>'}
  </section>`;
}

function historyItems(history: CompanySource[]) {
  return history.map((source) => `<li>${sourceEvidence(source, 'Earlier official source')}</li>`).join('');
}

type EarlierPaging = { kind: 'ready' | 'loading'; after: string } | { kind: 'complete' | 'retained' };

function evidenceChanged(a: CompanySource, b: CompanySource) {
  return !sameLabel(a, b) || a.publisher !== b.publisher || a.sourceUrl !== b.sourceUrl
    || a.finalUrl !== b.finalUrl || a.observedAt !== b.observedAt || a.publisherDate !== b.publisherDate
    || a.excerpt !== b.excerpt || a.channel?.destination !== b.channel?.destination
    || a.channel?.scope !== b.channel?.scope || a.channel?.instructions !== b.channel?.instructions
    || a.channel?.excerpt !== b.channel?.excerpt;
}

function messageFor(result: Exclude<CompanyFollowResult, { status: 'unconfirmed' }>) {
  return result.status === 'saved' ? 'Company followed.' : 'Already followed for this goal.';
}

/** A child-scoped view. Pending work may update only the same pane, and can
 * move focus only while the original activation still owns it. */
export function mountFollowedCompanies(
  host: HTMLElement,
  initial: Extract<CompanyShelf, { status: 'first_review' | 'empty' | 'available' }>,
  native: FollowedCompaniesNative,
  goalTitle: string,
  current: () => boolean,
  exclusionPort?: SavedEmployerExclusionPort,
  openApplicationPort?: OpenApplicationNative,
  companyNote?: PrivateExperiencePort,
  priorities?: { create: ReturnType<typeof createCompanyPrioritiesNative>; goalDetail: string },
  onImportCv?: (returned: () => void) => void,
) {
  const doc = host.ownerDocument;
  const view = doc.defaultView!;
  let companies = initial.status === 'available' ? initial.companies : [];
  let pane: AbortController | undefined;
  let disposed = false;
  let privateNote: ReturnType<typeof mountPrivateExperience> | undefined;
  let openApplication: ReturnType<typeof mountOpenApplication> | undefined;
  let priorityVisit: { panel: ReturnType<typeof mountCompanyPriorities>; back: () => void } | undefined;
  /** Words of the follow form, or typed there and not saved, which the page still holds. */
  let followForm: {
    mayLeave(): boolean;
    holds?(): boolean;
    closing?(): (TypedFollow & { unsettled: boolean }) | undefined;
  } | undefined;

  function mayLeave() {
    if (priorityVisit && !priorityVisit.panel.mayLeave()) {
      priorityVisit.panel.leave(priorityVisit.back);
      return false;
    }
    // The question about typed words stands on the company, not on its priorities.
    if (followForm?.holds?.()) priorityVisit?.back();
    return (followForm?.mayLeave() ?? true) && mayActOnCompany();
  }

  /** An action which stays with the company keeps the typed reason. */
  function mayActOnCompany() {
    return (openApplication?.mayLeave() ?? true) && (privateNote?.mayLeave() ?? true);
  }

  function begin(markup: string) {
    pane?.abort();
    const next = new AbortController();
    pane = next;
    host.innerHTML = markup;
    return {
      signal: next.signal,
      active: () => !disposed && pane === next && !next.signal.aborted && host.isConnected && current(),
    };
  }

  function find<T extends HTMLElement>(attribute: string) {
    return host.querySelector<T>(`[data-company-${attribute}]`)!;
  }

  function control(action: string) {
    return host.querySelector<HTMLButtonElement>(`[data-company-action="${action}"]`)!;
  }

  function listen(action: string, signal: AbortSignal, run: (button: HTMLButtonElement, event: MouseEvent) => void) {
    const button = control(action);
    button.addEventListener('click', event => {
      if (button.getAttribute('aria-disabled') !== 'true') run(button, event);
    }, { signal });
    return button;
  }

  function disable(button: HTMLButtonElement, value: boolean) {
    if (value) button.setAttribute('aria-disabled', 'true');
    else button.removeAttribute('aria-disabled');
  }

  function protectActivationKeys(controls: ReadonlySet<EventTarget>, signal: AbortSignal, blockDisabled = false) {
    let activation: { key: string; control: EventTarget; enter: boolean; editorAction?: boolean } | undefined;
    let replacement: HTMLTextAreaElement | undefined;
    const blockedKeys = new Set<string>();
    doc.addEventListener('keydown', event => {
      const key = verifiedOpeningActivationKey(event);
      if (!key || !event.target) return;
      if (replacement && event.repeat && event.key === 'Enter' && key === activation?.key && event.target === replacement
        && replacement.isConnected && doc.activeElement === replacement) {
        event.preventDefault();
        return;
      }
      if (!controls.has(event.target)) return;
      if (event.repeat || activation || blockedKeys.has(key)
        || (blockDisabled && (event.target as HTMLButtonElement).getAttribute('aria-disabled') === 'true')) {
        if (activation?.key !== key) blockedKeys.add(key);
        event.preventDefault();
      } else if (!event.defaultPrevented) {
        activation = { key, control: event.target, enter: event.key === 'Enter' };
      }
    }, { signal, capture: true });
    doc.addEventListener('keyup', event => {
      if (event.isComposing && activation?.editorAction && event.code === activation.key) {
        activation = undefined;
        replacement = undefined;
        return;
      }
      const key = verifiedOpeningActivationKey(event);
      if (!key) return;
      if (blockedKeys.delete(key)) event.preventDefault();
      if (activation?.key === key) {
        // A release belongs to the control that received the press.
        if (event.target !== activation.control) event.preventDefault();
        activation = undefined;
        replacement = undefined;
      }
    }, { signal, capture: true });
    doc.addEventListener('focusout', event => {
      if (event.target === replacement) replacement = undefined;
    }, { signal, capture: true });
    const releaseKeys = () => {
      activation = undefined;
      replacement = undefined;
      blockedKeys.clear();
    };
    view.addEventListener('blur', releaseKeys, { signal });
    doc.addEventListener('visibilitychange', () => { if (doc.hidden) releaseKeys(); }, { signal });
    return (opener: HTMLButtonElement, event: MouseEvent) => {
      const press = activation;
      if (event.detail !== 0 || event.defaultPrevented || press?.control !== opener || !press.enter) return;
      press.editorAction = true;
      return (field: HTMLTextAreaElement) => {
        if (signal.aborted || event.defaultPrevented || activation !== press || doc.activeElement !== field) return;
        replacement = field;
      };
    };
  }

  /** Whether focus is still this page's to move once an answer comes. A key which
   * moves neither focus, the selection nor the reading position does not end it. */
  function focusLease(trigger: HTMLElement, paneSignal: AbortSignal, duringFocusIn = false) {
    const temporary = new AbortController();
    const { signal } = temporary;
    const left = view.scrollX, top = view.scrollY;
    const pageScroll = captureDocumentScroll(doc);
    const scroller = doc.scrollingElement ?? doc.documentElement;
    const sameScroll = () => view.scrollX === left && view.scrollY === top && pageScroll.unchanged();
    const selectionPosition = (selection: Selection | null) => [
      selection?.anchorNode, selection?.anchorOffset, selection?.focusNode, selection?.focusOffset,
      selection?.rangeCount, selection?.isCollapsed,
    ] as const;
    const selection = doc.getSelection();
    let startingSelection = selectionPosition(selection);
    const sameSelection = () => selectionPosition(doc.getSelection())
      .every((value, index) => value === startingSelection[index]);
    let owns = doc.activeElement === trigger && doc.hasFocus() && selection?.isCollapsed !== false;
    const retire = () => { owns = false; };
    if (duringFocusIn && trigger instanceof HTMLButtonElement) {
      // A browser can move the collapsed caret onto a button just after
      // focusin. Accept only that move in this turn, keeping the scroll,
      // selection and input listeners active throughout the transfer.
      queueMicrotask(() => {
        if (!owns || signal.aborted || doc.activeElement !== trigger || !sameScroll()) return;
        const caret = doc.getSelection();
        if (caret?.isCollapsed && caret.rangeCount === 1 && caret.anchorNode === trigger && caret.anchorOffset === 0) {
          startingSelection = selectionPosition(caret);
        }
      });
    }
    for (const event of ['focusin', 'pointerdown', 'visibilitychange', 'input']) {
      doc.addEventListener(event, retire, { signal });
    }
    doc.addEventListener('selectionchange', () => {
      if (!sameSelection()) retire();
    }, { signal });
    // Scroll events on nested reading panes do not bubble to the window.
    doc.addEventListener('scroll', event => {
      if ((event.target !== doc && event.target !== scroller) || !sameScroll()) retire();
    }, { capture: true, passive: true, signal });
    for (const event of ['wheel', 'touchmove']) {
      doc.addEventListener(event, retire, { capture: true, passive: true, signal });
    }
    view.addEventListener('blur', retire, { signal });
    view.addEventListener('scroll', () => {
      if (!sameScroll()) retire();
    }, { signal });
    view.addEventListener('resize', retire, { signal });
    view.visualViewport?.addEventListener('scroll', retire, { signal });
    view.visualViewport?.addEventListener('resize', retire, { signal });
    const abort = () => { retire(); temporary.abort(); };
    paneSignal.addEventListener('abort', abort, { once: true });
    return {
      owns: () => owns && !doc.hidden && doc.activeElement === trigger && doc.hasFocus()
        && sameScroll() && sameSelection(),
      release() {
        paneSignal.removeEventListener('abort', abort);
        temporary.abort();
      },
    };
  }

  function returnToList(focusCompany?: CompanySummary) {
    const { signal } = begin(`
      <div class="company-list">
        ${initial.status === 'empty' && companies.length === 0 ? '<p class="supporting">No followed companies for this goal.</p>' : ''}
        ${companyButton('Follow a company', 'open-form', true)}
        ${companies.length ? `<ul class="company-rows">${companies.map(company =>
          `<li><button type="button" class="company-row" data-company-row="${escapeHtml(company.company)}">
            <span class="company-row-name">${escapeHtml(company.name)}</span>
            <span class="company-row-identity">${companyLabel(company)}</span>
          </button></li>`).join('')}</ul>` : ''}
      </div>`);
    const openForm = listen('open-form', signal, () => showForm());
    for (const row of host.querySelectorAll<HTMLButtonElement>('[data-company-row]')) {
      const company = companies.find(item => item.company === row.dataset.companyRow)!;
      row.addEventListener('click', () => openCompany(company), { signal });
    }
    if (focusCompany) {
      const row = Array.from(host.querySelectorAll<HTMLButtonElement>('[data-company-row]'))
        .find(button => button.dataset.companyRow === focusCompany.company);
      (row ?? openForm).focus();
    }
  }

  function remember(company: CompanySummary) {
    const at = companies.findIndex(item => item.company === company.company || sameLabel(item, company));
    companies = at < 0 ? [...companies, company] : companies.map((item, index) => index === at ? company : item);
    companies.sort((a, b) => {
      for (const [left, right] of [[a.name, b.name], [a.officialDomain, b.officialDomain], [a.qualifier ?? '', b.qualifier ?? '']]) {
        if (left !== right) return left < right ? -1 : 1;
      }
      return 0;
    });
  }

  async function readStoppedList(): Promise<StoppedShelf | null> {
    try {
      const shelf = await native.readShelf();
      return shelf && shelf.status !== 'unavailable' && isStoppedShelf(shelf) ? shelf : null;
    } catch {
      return null;
    }
  }

  /** The state of a list which stopped while the follow form was open, with the
   * typed text beside it. Its action brings both back to the form. */
  function showStoppedForm(shelf: StoppedShelf, words: TypedFollow, attempted: boolean) {
    const held = host.contains(doc.activeElement) || doc.activeElement === doc.body;
    const { active, signal } = begin(`
      <section class="company-pane" aria-label="Follow a company">
        <div data-company-stopped></div>
        ${words.address ? `<div class="field" data-company-stopped-words>
          <label for="company-stopped-address">Official company page</label>
          <input id="company-stopped-address" readonly>
        </div>` : ''}
        ${words.reason ? `<div class="field" data-company-stopped-words>
          <label for="company-stopped-reason">Why you follow</label>
          <textarea id="company-stopped-reason" rows="6" readonly dir="auto"></textarea>
        </div>` : ''}
        <section data-company-unsaved aria-labelledby="company-unsaved-heading" hidden>
          <h3 id="company-unsaved-heading" tabindex="-1">Leave without saving?</h3>
          <p data-company-unsaved-copy></p>
          <div class="actions">
            ${companyButton('Stay here', 'keep')}
            ${companyButton('Discard reason', 'discard')}
          </div>
        </section>
      </section>`);
    const page = host.querySelector<HTMLElement>('.company-pane')!;
    const panel = find('stopped');
    const content = host.closest<HTMLElement>('.followed-companies') ?? host;
    const address = host.querySelector<HTMLInputElement>('#company-stopped-address');
    const reason = host.querySelector<HTMLTextAreaElement>('#company-stopped-reason');
    if (address) address.value = words.address!;
    if (reason) reason.value = words.reason!;
    let holding = !!(words.address || words.reason);
    const unsaved = find('unsaved');
    const focusState = () => (panel.querySelector<HTMLElement>('button')
      ?? content.querySelector<HTMLElement>('#followed-companies-heading'))?.focus();
    const visit = {
      mayLeave() {
        if (disposed || !holding) return true;
        const { copy, discard } = clearing(words);
        find('unsaved-copy').textContent = copy;
        control('discard').textContent = discard;
        unsaved.hidden = false;
        host.querySelector<HTMLElement>('#company-unsaved-heading')!.focus();
        return false;
      },
      // Only a set up proves that the attempt saved no company.
      closing: () => holding
        ? { ...words, unsettled: attempted && shelf.status !== 'set_up_again' }
        : undefined,
    };
    followForm = visit;
    signal.addEventListener('abort', () => { if (followForm === visit) followForm = undefined; }, { once: true });
    listen('keep', signal, () => { unsaved.hidden = true; focusState(); });
    listen('discard', signal, () => {
      holding = false;
      unsaved.hidden = true;
      for (const field of host.querySelectorAll('[data-company-stopped-words]')) field.remove();
      focusState();
    });
    const state = stoppedFollowedCompanies({
      content, shelf, native, current: active, remember: () => {},
      beside: { panel, page, holding: () => holding },
      open: next => reopenForm(next, holding ? words : {}),
    });
    const status = content.querySelector('#followed-companies-status');
    if (status) {
      const answer = content.querySelector('#followed-companies-answer');
      answer?.setAttribute('role', 'status');
      answer?.setAttribute('aria-live', 'polite');
      status.textContent = state.status;
    }
    state.show();
    if (held) focusState();
  }

  function reopenForm(shelf: ReadShelf, words: TypedFollow) {
    companies = shelf.status === 'available' ? shelf.companies : [];
    showForm(words);
  }

  function showForm(words?: TypedFollow) {
    const { active, signal } = begin(`
      <section class="company-pane" aria-labelledby="company-form-heading">
        <h2 id="company-form-heading">Follow a company</h2>
        ${words && companies.length ? `<section class="company-reason" data-company-followed>
          <h3>Followed for this goal</h3>
          <ul>${companies.map(company => `<li>${escapeHtml(companyIdentity(company))}</li>`).join('')}</ul>
        </section>` : ''}
        <form data-company-lookup-form novalidate>
          <div class="field">
            <label for="company-official-page">Official company page</label>
            <input id="company-official-page" data-company-url type="url" inputmode="url" autocomplete="off" spellcheck="false">
          </div>
          <div class="actions">
            ${companyButton('Look up official source', 'lookup', true)}
          </div>
        </form>
        <div class="field">
          <label for="company-reason">Why you follow</label>
          <textarea id="company-reason" data-company-reason-field aria-describedby="company-reason-hint"></textarea>
          <p class="hint" id="company-reason-hint">Saved privately for this goal.</p>
        </div>
        <div data-company-review></div>
        <p data-company-note role="status" aria-live="polite" aria-atomic="true"></p>
        <p class="company-row-identity" data-company-confirmation hidden></p>
        <div class="actions">
          ${companyButton('Follow company', 'submit', true, 'hidden')}
          ${companyButton('Check this follow', 'check', true, 'hidden')}
          ${companyButton('Retry follow', 'retry', true, 'hidden')}
          ${companyButton('View saved company', 'view', true, 'hidden')}
          ${companyButton('Go back to the list', 'back')}
        </div>
        <section data-company-unsaved aria-labelledby="company-unsaved-heading" hidden>
          <h3 id="company-unsaved-heading" tabindex="-1">Leave without saving?</h3>
          <p data-company-unsaved-copy></p>
          <div class="actions">
            ${companyButton('Keep writing', 'keep')}
            ${companyButton('Discard reason', 'discard')}
          </div>
        </section>
      </section>`);
    const url = find<HTMLInputElement>('url');
    const reason = find<HTMLTextAreaElement>('reason-field');
    url.value = words?.address ?? '';
    reason.value = words?.reason ?? '';
    const reviewPanel = find('review');
    const confirmation = find('confirmation');
    const note = find('note');
    let revision = 0;
    let reviewed: CompanyReview | null = null;
    type FollowAction = 'submit' | 'check' | 'retry';
    let busy: 'lookup' | FollowAction | null = null;
    let frozenReason: string | null = null;
    let held = false;
    // The last answer proved that the attempt saved nothing.
    let notSaved = false;
    let retryChoice: string | null = null;
    const seenRetryChoices = new Set<string>();
    let committed: Exclude<CompanyFollowResult, { status: 'unconfirmed' }> | null = null;

    function announce(text: string) { note.textContent = text; }

    const unsaved = find('unsaved');
    function describeUnsaved() {
      const question = clearing({ reason: typed(reason.value), address: typed(url.value) });
      find('unsaved-copy').textContent = frozenReason !== null && !notSaved && !committed
        ? 'This ends Check for this attempt. If the company was saved, you’ll see it when you open Followed companies again.'
        : question.copy;
      control('discard').textContent = question.discard;
      // Held fields cannot be written in, so the button says what it does.
      control('keep').textContent = frozenReason === null ? 'Keep writing' : 'Stay here';
    }
    // A company which was already followed keeps its first reason, so only a
    // save records what is in the fields.
    function unrecorded() {
      return committed?.status !== 'saved' && !!(reason.value.trim() || url.value.trim());
    }
    const visit = {
      mayLeave() {
        if (!active() || !unrecorded()) return true;
        describeUnsaved();
        unsaved.hidden = false;
        host.querySelector<HTMLElement>('#company-unsaved-heading')!.focus();
        return false;
      },
      closing() {
        return unrecorded()
          ? { reason: typed(reason.value), address: typed(url.value),
            unsettled: frozenReason !== null && !notSaved && !committed }
          : undefined;
      },
    };
    followForm = visit;
    signal.addEventListener('abort', () => { if (followForm === visit) followForm = undefined; }, { once: true });

    function update() {
      const identity = reviewed ? companyIdentity(reviewed.source) : '';
      confirmation.hidden = !identity;
      if (confirmation.textContent !== identity) confirmation.textContent = identity;
      for (const button of [submit, check, retry, showSaved]) {
        if (identity) button.setAttribute('aria-label', `${button.textContent} · ${identity}`);
        else button.removeAttribute('aria-label');
      }
      const frozen = frozenReason !== null;
      url.readOnly = frozen;
      reason.readOnly = frozen;
      disable(lookup, frozen || busy === 'lookup');
      submit.hidden = !reviewed || (held || committed !== null) && doc.activeElement !== submit;
      disable(submit, frozen || !reviewed);
      check.hidden = !held && doc.activeElement !== check;
      disable(check, busy !== null || !held);
      check.classList.toggle('button-primary', retryChoice === null);
      check.classList.toggle('button-secondary', retryChoice !== null);
      retry.hidden = retryChoice === null && doc.activeElement !== retry;
      disable(retry, busy !== null || retryChoice === null);
      showSaved.hidden = committed === null;
      // An open question about leaving follows the fields and the attempt.
      if (unsaved.hidden) return;
      if (unrecorded()) { describeUnsaved(); return; }
      const asked = unsaved.contains(doc.activeElement);
      unsaved.hidden = true;
      if (asked) focusWorkspaceControl(showSaved, confirmation);
    }

    function discardReview() {
      if (reviewed) void native.retire(reviewed.review);
      reviewed = null;
      retryChoice = null;
      reviewPanel.replaceChildren();
    }

    async function lookupSource() {
      if (!active() || frozenReason !== null || busy) return;
      if (!officialPageUrl(url.value)) {
        url.setAttribute('aria-invalid', 'true');
        announce('Enter a full HTTPS address for the official company page.');
        url.focus();
        return;
      }
      const addressed = url.value;
      const attempt = ++revision;
      discardReview();
      busy = 'lookup';
      url.removeAttribute('aria-invalid');
      announce('Looking up the official source…');
      update();
      let reply: CompanyReview | null = null;
      try { reply = await native.review(addressed); } catch { /* The form remains available for another deliberate lookup. */ }
      if (!active() || revision !== attempt || addressed !== url.value) {
        if (reply && current()) void native.retire(reply.review);
        return;
      }
      busy = null;
      if (!reply || reply.goal !== goalTitle) {
        if (reply) void native.retire(reply.review);
        // A stopped list refuses every lookup. Say that, not that the page is wrong.
        busy = 'lookup';
        const stopped = await readStoppedList();
        if (!active() || revision !== attempt || addressed !== url.value) return;
        busy = null;
        if (stopped) {
          showStoppedForm(stopped, { address: typed(url.value), reason: typed(reason.value) }, false);
          return;
        }
        announce('The official company page could not be verified. Check the address and look it up again.');
      } else {
        reviewed = reply;
        const observed = reply.source;
        reviewPanel.innerHTML = `<section class="company-review" aria-labelledby="company-review-heading">
          <h3 id="company-review-heading">${escapeHtml(observed.name)}</h3>
          <p class="supporting">${companyLabel(observed)}</p>
          ${sourceEvidence(observed, 'Official source', true)}
          ${reply.firstUse ? '<p class="company-setup-note">Following this company also sets up saved companies for you.</p>' : ''}
        </section>`;
        announce('Official page verified. Review the evidence before following.');
      }
      update();
    }

    async function save(trigger: HTMLButtonElement, action: FollowAction, event?: MouseEvent) {
      if (!active() || !reviewed || busy || committed) return;
      const choice = retryChoice;
      if (action === 'submit') {
        if (frozenReason !== null) return;
        if (!companyText(reason.value, 4096)) {
          reason.setAttribute('aria-invalid', 'true');
          announce('Enter a reason of up to 4,096 bytes.');
          reason.focus();
          if (event) captureFollowActivation(trigger, event)?.(reason);
          return;
        }
        frozenReason = reason.value;
      } else if (!held || frozenReason === null || (action === 'retry' && choice === null)) {
        return;
      }
      const token = reviewed;
      const originalReason = frozenReason;
      const focus = focusLease(trigger, signal);
      // A newer Check invalidates the displayed choice before it is sent.
      // Retry also consumes the local copy before awaiting native custody.
      retryChoice = null;
      if (action !== 'check') notSaved = false;
      busy = action;
      announce(action === 'check' ? 'Checking the original follow…' : 'Saving this follow…');
      update();
      const result = await (action === 'check' ? native.checkReview(token.review)
        : action === 'retry' && choice !== null ? native.retry(token.review, originalReason, choice)
          : native.submit(token.review, originalReason));
      if (action === 'check' && result.status === 'unconfirmed' && active() && reviewed === token) {
        // The follow may have left the list stopped, where Check can never confirm it.
        const stopped = await readStoppedList();
        if (stopped && active() && reviewed === token) {
          focus.release();
          showStoppedForm(stopped, { address: typed(url.value), reason: typed(reason.value) }, true);
          return;
        }
      }
      const canMove = focus.owns();
      focus.release();
      if (!active() || reviewed !== token) return;
      busy = null;
      if (result.status === 'busy') {
        // The attempt was not run, so what it started from still holds: the
        // typed fields of a first attempt, or the offer to retry.
        if (action === 'submit') frozenReason = null;
        else {
          notSaved = true;
          retryChoice = choice;
        }
        announce(stillBusy);
        update();
        if (canMove) focusWorkspaceControl(action === 'submit' ? submit : retry, confirmation);
        update();
      } else if (result.status === 'not_saved' && result.retry === null) {
        // Nothing was written and this review can't be tried again, so the
        // words go back to the person for a fresh lookup.
        discardReview();
        frozenReason = null;
        held = false;
        announce(action === 'check'
          ? 'Not saved. Your reason is still here. You can look up the official page again, then follow. If that does not save it either, return to the goal and open Followed companies again to see what is saved.'
          : 'Not saved. This review is more than five minutes old. Look up the official page again, then follow. Your reason is still here.');
        update();
        if (canMove) focusWorkspaceControl(lookup, note);
        else if (doc.activeElement === trigger) lookup.focus({ preventScroll: true });
        update();
      } else if (result.status === 'not_saved') {
        held = true;
        notSaved = true;
        if (result.retry !== null && !seenRetryChoices.has(result.retry)) {
          seenRetryChoices.add(result.retry);
          retryChoice = result.retry;
        }
        announce(retryChoice
          ? 'This attempt didn’t save the company. Retry with the same page and reason.'
          : 'This attempt didn’t save the company. Return to the goal and reopen Followed companies to see what’s saved.');
        update();
        if (canMove && retryChoice) focusWorkspaceControl(retry, confirmation);
      } else if (result.status === 'unconfirmed' || !sameLabel(result.company, token.source)) {
        held = true;
        notSaved = false;
        announce('The follow is unconfirmed. Use Check this follow to look for the original result.');
        update();
        if (canMove) {
          focusWorkspaceControl(check, confirmation);
          update();
        }
      } else {
        committed = result;
        held = false;
        remember(result.company);
        announce(messageFor(result));
        update();
        if (canMove) openCompany(result.company, messageFor(result), unsavedReason());
      }
    }

    // A company which was already followed keeps its first reason.
    const unsavedReason = () => committed?.status === 'already_followed' ? reason.value : undefined;

    const lookup = listen('lookup', signal, lookupSource);
    const submit = listen('submit', signal, (trigger, event) => { void save(trigger, 'submit', event); });
    const check = listen('check', signal, trigger => { void save(trigger, 'check'); });
    const retry = listen('retry', signal, trigger => { void save(trigger, 'retry'); });
    const showSaved = listen('view', signal, () => {
      if (committed) openCompany(committed.company, messageFor(committed), unsavedReason());
    });
    function leaveForm() {
      discardReview();
      returnToList();
      control('open-form').focus();
    }
    listen('back', signal, () => { if (mayLeave()) leaveForm(); });
    const keep = listen('keep', signal, (trigger, event) => {
      unsaved.hidden = true;
      if (frozenReason !== null) {
        const next = [showSaved, retry, check, submit].find(button => !button.hidden);
        if (next) focusWorkspaceControl(next, confirmation);
        return;
      }
      if (!reason.value.trim()) { url.focus(); return; }
      reason.focus();
      captureFollowActivation(trigger, event)?.(reason);
    });
    listen('discard', signal, leaveForm);
    find<HTMLFormElement>('lookup-form').addEventListener('submit', event => {
      event.preventDefault();
      if (lookup.getAttribute('aria-disabled') !== 'true') void lookupSource();
    }, { signal });
    url.addEventListener('input', () => {
      if (frozenReason === null) {
        revision++;
        busy = null;
        url.removeAttribute('aria-invalid');
        discardReview();
        announce('');
        update();
      }
    }, { signal });
    reason.addEventListener('input', () => {
      reason.removeAttribute('aria-invalid');
      update();
    }, { signal });
    signal.addEventListener('abort', () => {
      retryChoice = null;
      if (reviewed && !committed) void native.retire(reviewed.review);
    }, { once: true });

    const captureFollowActivation = protectActivationKeys(new Set([submit, check, retry, keep]), signal);
    update();
    // A returning form leaves focus to the action which brought it back.
    if (!words) url.focus();
  }

  function openCompany(company: CompanySummary, outcome?: string, typedReason?: string) {
    const { active, signal } = begin(`
      <section class="company-pane" aria-label="Saved company details" aria-busy="true">
        <h2 id="company-detail-heading" tabindex="-1" aria-label="${escapeHtml(companyIdentity(company))}">${escapeHtml(company.name)}</h2>
        <p class="company-row-identity">${companyLabel(company)}</p>
        ${outcome ? `<p class="success">${escapeHtml(outcome)}</p>` : ''}
        <p data-company-note role="status" aria-live="polite" aria-atomic="true">Reading saved company evidence…</p>
        <div class="actions">${companyButton('Go back to the list', 'back')}</div>
        ${typedReason ? `<section class="company-reason" data-company-typed-reason>
          <h3>The reason you just typed (not saved)</h3>
          <p class="company-exact-text" dir="auto">${escapeHtml(typedReason)}</p>
        </section>
        <section data-company-unsaved aria-labelledby="company-unsaved-heading" hidden>
          <h3 id="company-unsaved-heading" tabindex="-1">Leave without saving?</h3>
          <p>The reason you just typed will be cleared. The earlier reason stays.</p>
          <div class="actions">
            ${companyButton('Stay here', 'keep')}
            ${companyButton('Discard reason', 'discard')}
          </div>
        </section>` : ''}
        <div data-company-detail></div>
        ${exclusionPort ? '<div data-company-exclusion-review></div>' : ''}
        <p class="company-source-notice" data-company-source-note role="status" aria-live="polite" aria-atomic="true"></p>
      </section>
      ${priorities ? '<div data-company-priority-visit hidden></div>' : ''}`);
    listen('back', signal, () => { if (mayLeave()) returnToList(company); });
    host.querySelector<HTMLElement>('#company-detail-heading')!.focus();
    const note = find('note');
    const detail = find('detail');
    const sourceNotice = find('source-note');
    const identity = companyIdentity(company);
    let kept = typedReason || undefined;
    function forgetTyped() {
      kept = undefined;
      host.querySelector('[data-company-typed-reason]')?.remove();
      host.querySelector('[data-company-unsaved]')?.remove();
    }
    if (kept) {
      const unsaved = find('unsaved');
      const visit = {
        mayLeave() {
          if (disposed || !kept) return true;
          unsaved.hidden = false;
          host.querySelector<HTMLElement>('#company-unsaved-heading')!.focus();
          return false;
        },
        holds: () => !!kept,
        closing: () => kept ? { reason: kept, unsettled: false } : undefined,
      };
      followForm = visit;
      signal.addEventListener('abort', () => { if (followForm === visit) followForm = undefined; }, { once: true });
      listen('keep', signal, () => {
        unsaved.hidden = true;
        host.querySelector<HTMLElement>('#company-detail-heading')!.focus();
      });
      // A draft or note on this page still gets its own question.
      listen('discard', signal, () => { forgetTyped(); if (mayLeave()) returnToList(company); });
    }
    // Keep ownership of a held press when a local reread replaces the buttons.
    const sourceActions = new Set<EventTarget>();
    if (priorities || native.officialCompanyChecks || native.officialCompanyWebsites || openApplicationPort) {
      protectActivationKeys(sourceActions, signal, true);
    }
    let rendered: AbortController | undefined;
    let activeEvidence: string | null = null;
    let exclusion: ReturnType<typeof mountSavedEmployerExclusion> | undefined;

    function retireExclusion() {
      exclusion?.dispose();
      exclusion = undefined;
    }

    function retireEvidence() {
      retireExclusion();
      privateNote?.dispose();
      privateNote = undefined;
      if (activeEvidence === null) return;
      const evidence = activeEvidence;
      activeEvidence = null;
      void native.retireEvidence(company.company, evidence);
    }

    signal.addEventListener('abort', () => {
      rendered?.abort();
      retireEvidence();
    }, { once: true });

    async function readDetail(): Promise<CompanyDetails | null> {
      let result: CompanyDetails | null;
      try { result = await native.read(company.company); }
      catch { return null; }
      if (result && (!active() || result.company.company !== company.company || !sameLabel(result.company, company))) {
        void native.retireEvidence(company.company, result.evidence);
        return null;
      }
      return result;
    }

    function showDetail(value: CompanyDetails, historyOpen = false, priorityOpener?: HTMLButtonElement,
      keptWords?: OpenApplicationIntent) {
      rendered?.abort();
      rendered = new AbortController();
      const detailSignal = rendered.signal;
      const stillReading = () => active() && !detailSignal.aborted;
      const sameEvidence = () => stillReading() && activeEvidence === value.evidence;
      let sourceRetired = false, sourceReadPending = false;
      const admits = () => sameEvidence() && !sourceRetired;
      activeEvidence = value.evidence;
      sourceActions.clear();
      const historicalOriginal = evidenceChanged(value.original, value.current);
      const lastSuccess = value.checkStatus === 'unavailable' || value.checkStatus === 'wrong_publisher';
      const otherHistory = (history: CompanySource[]) => historicalOriginal
        ? history.filter(source => evidenceChanged(source, value.original))
        : history;
      note.textContent = '';
      detail.innerHTML = `
        <section class="company-reason"><h3>Why you follow</h3><p class="company-exact-text" data-company-reason>${escapeHtml(value.reason)}</p></section>
        ${openApplicationPort ? '<section class="company-open-application" data-open-application aria-labelledby="open-application-heading"></section>' : ''}
        <div data-company-current-source>
          <p class="company-source-state" id="company-source-disposition">${escapeHtml(statusCopy[value.checkStatus])}</p>
          ${lastSuccess ? '<p class="supporting">Last successful observation</p>' : ''}
          ${sourceEvidence(value.current, 'Official source', false, native.officialCompanyWebsites
            ? { identity, status: value.checkStatus } : undefined)}
          ${priorities ? `<div class="actions">${companyButton('Priorities for this goal', 'open-priorities')}</div>` : ''}
        </div>
        ${openApplicationPort ? `<div class="actions">${companyButton('Read saved company evidence', 'read-after-draft', false, 'hidden')}</div>` : ''}

        ${historicalOriginal || value.history.length || value.more ? `<details class="company-disclosure company-history" data-company-history${historyOpen ? ' open' : ''}>
          <summary>Earlier observations</summary>
          ${historicalOriginal ? sourceEvidence(value.original, 'Original reviewed source') : ''}
          <ol data-company-history-items>${historyItems(otherHistory(value.history))}</ol>
          ${companyButton('Load earlier observations', 'history', false, value.more ? '' : 'hidden')}
          <p data-company-history-note role="status" aria-live="polite"></p>
        </details>` : ''}
        <div class="actions">${companyButton('Check saved follow', 'check-saved', false,
          `aria-label="Check saved follow · ${escapeHtml(identity)}"`)}</div>
        <p data-company-check-note role="status" aria-live="polite" aria-atomic="true"></p>
        <div class="company-source-check"${native.officialCompanyChecks ? '' : ' hidden'}>
          <p id="company-check-page" class="hint">Checks the saved page ${escapeHtml(value.current.sourceUrl)}. No application is sent.</p>
          <div class="actions">
            ${companyButton('Check official source', 'check-official', false,
              `aria-label="Check official source · ${escapeHtml(identity)}" aria-describedby="company-check-page"`)}
            ${companyButton('View saved result', 'read-saved', false, 'hidden')}
          </div>
          <p data-company-kept-source class="hint" hidden></p>
        </div>
        ${exclusionPort ? '<div data-company-exclusion-action></div>' : ''}`;

      if (priorityOpener) control('open-priorities').replaceWith(priorityOpener);
      const verified = value.checkStatus === 'confirmed' || value.checkStatus === 'unchanged';
      if (exclusionPort && verified) {
        exclusion = mountSavedEmployerExclusion({
          opener: find('exclusion-action'), panel: find('exclusion-review'), source: detail,
          evidence: value.evidence, port: exclusionPort, current: admits,
        });
        detailSignal.addEventListener('abort', retireExclusion, { once: true });
      }
      const notePort = companyNote ?? exclusionPort?.privateExperience;
      let resetNote: (() => void) | undefined;
      if (notePort && !verified) {
        const held = doc.createElement('p');
        held.className = 'hint';
        held.dataset.companyNoteHeld = '';
        held.textContent = 'Private notes for this company open only while its official source is confirmed. A note you saved is kept.';
        find('reason').closest('.company-reason')!.after(held);
      }
      if (notePort && verified) {
        const noteRoot = doc.createElement('div');
        noteRoot.className = 'company-private-note';
        find('reason').closest('.company-reason')!.after(noteRoot);
        let openedNote: ReturnType<typeof mountPrivateExperience> | undefined;
        resetNote = () => {
          openedNote?.dispose();
          openedNote = mountPrivateExperience({
            root: noteRoot, target: { kind: 'company', evidence: value.evidence },
            employer: identity, port: notePort, current: admits,
            ordinary: companyNote ? {
              captureFocus: (trigger, duringFocusIn) => focusLease(trigger, detailSignal, duringFocusIn),
              protectActivation: (controls, noteSignal) => protectActivationKeys(controls, noteSignal, true),
            } : undefined,
          });
          privateNote = openedNote;
        };
        resetNote();
        detailSignal.addEventListener('abort', () => {
          openedNote?.dispose();
          if (privateNote === openedNote) privateNote = undefined;
        }, { once: true });
      }

      let resolution: CompanySourceCheck | undefined;
      let refreshing = false;
      const keptSource = find('kept-source');
      const website = detail.querySelector<HTMLButtonElement>('[data-company-action="open-source"]');
      const websiteNotice = detail.querySelector<HTMLElement>('[data-company-website-note]');
      let websiteNeedsReread = false;
      const history = host.querySelector<HTMLDetailsElement>('[data-company-history]');
      const historyNote = history?.querySelector<HTMLElement>('[data-company-history-note]');
      const historyControl = history?.querySelector<HTMLButtonElement>('[data-company-action="history"]');
      let paging: EarlierPaging = value.more ? { kind: 'ready', after: value.more } : { kind: 'complete' };

      function retainHistory() {
        // A new detail selection can replace the cursor before it produces a
        // reply. Keep existing rows, but neither use nor append that cursor.
        if (paging.kind !== 'ready' && paging.kind !== 'loading') return;
        paging = { kind: 'retained' };
        if (historyControl) disable(historyControl, true);
        if (historyNote) historyNote.textContent = 'Reading a fresh saved detail. Earlier observations already shown remain available.';
      }
      const offerRead = (result: CompanySourceCheck) => {
        resolution = result;
        readSaved.textContent = result.status === 'unconfirmed' ? 'Read saved evidence' : 'View saved result';
        readSaved.hidden = false;
        disable(readSaved, false);
        keptSource.hidden = false;
        keptSource.textContent = result.status === 'unavailable' || result.status === 'wrong_publisher'
          ? 'The dated evidence still shown is the last successful observation.'
          : 'The dated evidence still shown is from before this check.';
        if (openApplication) {
          keptSource.textContent += ` Use “${readSaved.textContent}” before preparing a new application.`;
        }
        if (paging.kind === 'retained' && historyNote) {
          historyNote.textContent = `Use ${readSaved.textContent} to continue loading earlier observations.`;
        }
      };

      function offerWebsiteRead(button: HTMLButtonElement) {
        button.hidden = false;
        disable(button, false);
        if (paging.kind === 'retained' && historyNote) {
          historyNote.textContent = 'Use Read saved evidence to continue loading earlier observations.';
        }
      }

      async function reread(focus: ReturnType<typeof focusLease>, button: HTMLButtonElement,
        attempted: CompanySourceCheck | 'website' | 'saved-draft', deliberate = false,
        kept?: () => OpenApplicationIntent | undefined): Promise<boolean> {
        // Words which go to the next page are not left behind.
        if (!kept && !mayActOnCompany()) { focus.release(); return false; }
        refreshing = true;
        disable(button, true);
        if (attempted === 'saved-draft') note.textContent = 'Reading saved company evidence…';
        retainHistory();
        retireEvidence();
        const latest = await readDetail();
        const canUpdate = focus.owns();
        focus.release();
        if (!stillReading()) {
          if (latest) void native.retireEvidence(company.company, latest.evidence);
          return false;
        }
        refreshing = false;
        const keptWords = kept?.();
        const matchingStatus = attempted === 'website' || attempted === 'saved-draft' || attempted.status === 'unconfirmed'
          || latest?.checkStatus === attempted.status;
        if (!latest || latest.evidence === value.evidence || !matchingStatus || !canUpdate) {
          if (latest) void native.retireEvidence(company.company, latest.evidence);
          if (attempted === 'saved-draft') {
            note.textContent = latest && latest.evidence !== value.evidence
              ? 'The dated evidence is still shown. Read it again when you’re ready.'
              : 'Could not read the saved company evidence. You can try reading it again.';
            disable(button, false);
            // The shown evidence is gone, so reading it again must be offered.
            retireSource();
          } else if (attempted === 'website') {
            if (websiteNotice) websiteNotice.textContent = latest && latest.evidence !== value.evidence
              ? 'The dated evidence is still shown. Read it again when you’re ready.'
              : 'Could not read the saved evidence. You can try reading it again.';
            offerWebsiteRead(button);
          } else if (!latest || latest.evidence === value.evidence || !matchingStatus) {
            sourceNotice.textContent = `The check result could not be confirmed for ${identity}. You can read the saved evidence.`;
            offerRead({ status: 'unconfirmed' });
          } else {
            if (attempted.status !== 'unconfirmed') {
              sourceNotice.textContent = `${sourceCheckCopy[attempted.status]} ${identity}.`;
            }
            offerRead(attempted);
          }
          if (canUpdate) button.focus({ preventScroll: true });
          return false;
        }
        if (attempted !== 'website' && attempted !== 'saved-draft') {
          sourceNotice.textContent = attempted.status === 'unconfirmed'
            ? `Showing saved evidence for ${identity}. The earlier check remains unconfirmed.`
            : `${sourceCheckCopy[attempted.status]} ${identity}.`;
        }
        const wasHistoryOpen = history?.open ?? false;
        showDetail(latest, wasHistoryOpen, undefined, keptWords);
        // The new page prepares these words and places the focus itself.
        if (keptWords) return true;
        if (attempted === 'saved-draft') note.textContent = `Saved company evidence refreshed for ${identity}.`;
        if (attempted === 'website') {
          const destination = detail.querySelector<HTMLButtonElement>('[data-company-action="open-source"]')
            ?? detail.querySelector<HTMLElement>('#company-current-page');
          destination?.focus({ preventScroll: true });
        } else if (deliberate) {
          const earlier = wasHistoryOpen ? host.querySelector<HTMLDetailsElement>('[data-company-history]') : null;
          const more = earlier?.querySelector<HTMLButtonElement>('[data-company-action="history"]:not([hidden])');
          const destination = more ?? earlier?.querySelector<HTMLElement>('summary')
            ?? host.querySelector<HTMLElement>('#company-detail-heading');
          if (attempted === 'saved-draft' && !wasHistoryOpen && destination) {
            focusWorkspaceControl(destination, note);
          } else {
            destination?.focus({ preventScroll: true });
          }
        } else {
          control('check-official').focus({ preventScroll: true });
        }
        return true;
      }

      /** Nothing on this page may act on the shown evidence any more. */
      function retireSource() {
        sourceRetired = true;
        retireExclusion();
        privateNote?.dispose();
        privateNote = undefined;
        retainHistory();
        disable(control('check-official'), true);
        if (website) disable(website, true);
        if (priorities) disable(control('open-priorities'), true);
        if (openApplicationPort) control('read-after-draft').hidden = false;
      }

      function setSourceReadPending(pending: boolean) {
        sourceReadPending = pending;
        if (priorities) disable(control('open-priorities'), pending || !admits());
        openApplication?.refreshAvailability();
      }

      const checkOfficial = listen('check-official', detailSignal, trigger => {
        if (!native.officialCompanyChecks || !admits() || openApplication?.busy() || !mayActOnCompany()) return;
        setSourceReadPending(true);
        retireExclusion();
        privateNote?.dispose();
        privateNote = undefined;
        disable(trigger, true);
        if (website) disable(website, true);
        const focus = focusLease(trigger, detailSignal);
        sourceNotice.textContent = `Checking the official page for ${identity}…`;
        void native.checkOfficialSource(company.company, value.evidence, admits).then(result => {
          if (!stillReading()) { focus.release(); return; }
          if (result.status !== 'unconfirmed' && focus.owns()) {
            void reread(focus, readSaved, result);
          } else {
            sourceNotice.textContent = `${sourceCheckCopy[result.status]} ${identity}.`;
            offerRead(result);
            const moveToRead = focus.owns();
            focus.release();
            if (moveToRead) readSaved.focus({ preventScroll: true });
          }
        });
      });
      const readSaved = listen('read-saved', detailSignal, trigger => {
        if (!resolution || refreshing) return;
        void reread(focusLease(trigger, detailSignal), trigger, resolution, true);
      });
      if (native.officialCompanyChecks) {
        sourceActions.add(checkOfficial);
        sourceActions.add(readSaved);
      }
      if (website && websiteNotice) {
        const readWebsite = listen('read-website', detailSignal, trigger => {
          if (!websiteNeedsReread || refreshing) return;
          void reread(focusLease(trigger, detailSignal), trigger, 'website');
        });
        listen('open-source', detailSignal, trigger => {
          if (!admits() || openApplication?.busy() || !mayActOnCompany()) return;
          setSourceReadPending(true);
          disable(trigger, true);
          disable(checkOfficial, true);
          websiteNotice.textContent = 'Opening the saved page…';
          void native.openSourceWebsite(company.company, value.evidence, admits).then(result => {
            if (!stillReading()) return;
            websiteNotice.textContent = websiteCopy[result.status];
            websiteNeedsReread = result.status === 'stale' || result.status === 'unconfirmed';
            if (websiteNeedsReread) {
              offerWebsiteRead(readWebsite);
              return;
            }
            setSourceReadPending(false);
            disable(trigger, false);
            disable(checkOfficial, false);
          });
        });
        sourceActions.add(website);
        sourceActions.add(readWebsite);
      }
      if (openApplicationPort) {
        const refreshAfterSave = listen('read-after-draft', detailSignal, trigger => {
          if (!sourceRetired || refreshing) return;
          void reread(focusLease(trigger, detailSignal), trigger, 'saved-draft', true);
        });
        sourceActions.add(refreshAfterSave);
        const opened = mountOpenApplication({
          root: detail.querySelector<HTMLElement>('[data-open-application]')!,
          goal: goalTitle, identity, evidence: value.evidence, source: value.current, signal: detailSignal, onImportCv,
          initiallyHeld: lastSuccess ? 'unverified' : value.current.channel === null ? 'no_channel' : undefined,
          current: sameEvidence, canPrepare: () => admits() && !sourceReadPending, port: openApplicationPort,
          showSource: (source, historical) => sourceEvidence(source, 'Official application instructions', true,
            undefined, historical ? 'h6' : 'h5'),
          focusLease: target => focusLease(target, detailSignal),
          protect: controls => protectActivationKeys(controls, detailSignal, true),
          onPrepare() {
            if (privateNote?.mayLeave() === false) return false;
            resetNote?.();
            return true;
          },
          onSave(reason) {
            // A second personal outcome can use a freshly read historical draft.
            // Live source actions and new drafts still need a new company read.
            if (reason === 'personal-record' && sourceRetired) {
              return sameEvidence() && !refreshing && !sourceReadPending && !privateNote;
            }
            if (!admits() || sourceReadPending || privateNote?.mayLeave() === false) return false;
            retireSource();
            return true;
          },
          kept: keptWords,
          mayReadAgain: () => privateNote?.mayLeave() !== false,
          async onReadAgain(kept, trigger) {
            if (refreshing || sourceReadPending) return false;
            return reread(focusLease(trigger, detailSignal), trigger, 'saved-draft', true, kept);
          },
          focusRead() {
            // A read which is still running has not offered this yet.
            refreshAfterSave.hidden = false;
            refreshAfterSave.focus();
          },
        });
        openApplication = opened;
        detailSignal.addEventListener('abort', () => {
          if (openApplication === opened) openApplication = undefined;
        }, { once: true });
      }
      if (priorities) {
        const owner = note.closest<HTMLElement>('.company-pane')!;
        const visitHost = find('priority-visit');
        const opener = listen('open-priorities', detailSignal, trigger => {
          if (priorityVisit || !admits() || sourceReadPending || openApplication?.busy() || !mayActOnCompany()) return;
          const scroll = captureDocumentScroll(doc);
          const priorityCurrent = () => admits() && !visitHost.hidden && visitHost.isConnected;
          const api = priorities.create(value.evidence, priorityCurrent);
          let submitted = false;

          async function refreshAfterPrioritySave(restoreFocus: boolean) {
            const invalidated = rendered;
            const historyWasOpen = detail.querySelector<HTMLDetailsElement>('[data-company-history]')?.open ?? false;
            const heading = host.querySelector<HTMLElement>('#company-detail-heading')!;
            const retry = doc.createElement('button');
            retry.type = 'button';
            retry.className = 'button button-secondary';
            retry.textContent = 'Read saved company evidence again';
            retry.hidden = true;
            sourceNotice.after(retry);

            // The comparison write can invalidate the physical evidence
            // witness even when its outcome could not be acknowledged.
            detail.hidden = true;
            retireEvidence();
            invalidated?.abort();
            if (restoreFocus) heading.focus({ preventScroll: true });

            async function refresh(lease?: ReturnType<typeof focusLease>) {
              retry.hidden = true;
              owner.setAttribute('aria-busy', 'true');
              sourceNotice.textContent = 'Reading fresh evidence for ' + identity + '…';
              const latest = await readDetail();
              const restore = lease?.owns();
              lease?.release();
              if (!active() || rendered !== invalidated) {
                if (latest) void native.retireEvidence(company.company, latest.evidence);
                return;
              }
              owner.removeAttribute('aria-busy');
              if (!latest || latest.evidence === value.evidence) {
                if (latest) void native.retireEvidence(company.company, latest.evidence);
                sourceNotice.textContent = 'Could not read fresh evidence for ' + identity + '. Try reading it again.';
                retry.hidden = false;
                if (restore) retry.focus({ preventScroll: true });
                return;
              }
              sourceNotice.textContent = '';
              retry.remove();
              showDetail(latest, historyWasOpen, trigger);
              detail.hidden = false;
              note.textContent = 'Saved details for ' + identity + '.';
              if (restore) {
                trigger.focus({ preventScroll: true });
                scroll.restore();
              }
            }

            retry.addEventListener('click', () => {
              if (retry.hidden || !active() || rendered !== invalidated) return;
              const move = doc.activeElement === retry;
              if (move) heading.focus({ preventScroll: true });
              void refresh(move ? focusLease(heading, signal) : undefined);
            }, { signal });
            await refresh(restoreFocus ? focusLease(heading, signal) : undefined);
          }

          function back() {
            if (!priorityCurrent()) return;
            const restore = !doc.hidden && doc.hasFocus() && visitHost.contains(doc.activeElement) &&
              doc.getSelection()?.isCollapsed !== false;
            priorityVisit?.panel.dispose();
            priorityVisit = undefined;
            visitHost.hidden = true;
            owner.hidden = false;
            if (submitted) {
              void refreshAfterPrioritySave(restore);
            } else if (restore && trigger.isConnected) {
              trigger.focus({ preventScroll: true });
              scroll.restore();
            }
          }
          visitHost.hidden = false;
          owner.hidden = true;
          const panel = mountCompanyPriorities({
            host: visitHost,
            api: {
              ...api,
              async read() {
                const state = await api.read();
                if (state.pendingRequestId) submitted = true;
                return state;
              },
              save(requestId) {
                submitted = true;
                return api.save(requestId);
              },
            },
            current: priorityCurrent,
            onBack: back, goalTitle, goalDetail: priorities.goalDetail,
            company: identity, authority: value.original.sourceUrl,
          });
          priorityVisit = { panel, back };
        });
        sourceActions.add(opener);
        detailSignal.addEventListener('abort', () => {
          priorityVisit?.panel.dispose();
          priorityVisit = undefined;
          visitHost.hidden = true;
          owner.hidden = false;
        }, { once: true });
      }
      listen('check-saved', detailSignal, trigger => {
        disable(trigger, true);
        const status = find('check-note');
        status.textContent = 'Checking the original follow…';
        void native.checkSaved(company.company).then(result => {
          if (!stillReading()) return;
          disable(trigger, false);
          status.textContent = result.status !== 'unconfirmed' && sameLabel(result.company, company)
            ? result.status === 'saved' ? 'Original follow confirmed.' : 'Already followed for this goal.'
            : 'Could not confirm the original follow.';
        });
      });
      if (history && historyNote) {
        listen('history', detailSignal, trigger => {
          if (paging.kind !== 'ready') return;
          const pending = { kind: 'loading', after: paging.after } as const;
          paging = pending;
          disable(trigger, true);
          historyNote.textContent = 'Reading earlier observations…';
          const unavailable = () => {
            if (!stillReading() || paging !== pending) return;
            paging = { kind: 'ready', after: pending.after };
            disable(trigger, false);
            historyNote.textContent = 'Earlier observations are unavailable.';
          };
          void native.history(company.company, pending.after).then(page => {
            if (!stillReading() || paging !== pending) return;
            if (!page) { unavailable(); return; }
            paging = page.more ? { kind: 'ready', after: page.more } : { kind: 'complete' };
            disable(trigger, false);
            find('history-items').insertAdjacentHTML('beforeend', historyItems(otherHistory(page.history)));
            historyNote.textContent = page.more ? 'Earlier observations loaded.' : 'All saved observations are shown.';
            if (!page.more) {
              if (doc.activeElement === trigger) {
                historyNote.tabIndex = -1;
                historyNote.focus({ preventScroll: true });
              }
              trigger.hidden = true;
            }
          }, unavailable);
        });
      }
    }

    void readDetail().then(value => {
      if (!active()) return;
      // The saved reason says the same, so nothing would be lost.
      if (value && value.reason === kept) forgetTyped();
      if (value) showDetail(value);
      note.closest('.company-pane')?.removeAttribute('aria-busy');
      note.textContent = value ? `Saved details for ${identity}.` : 'The saved company evidence is unavailable.';
    });
  }

  /** Removes everything read from a closed visit. True when a view stays
   * instead, which keeps the words that were not saved, or not confirmed as
   * saved, until the person leaves, or says that a private note was removed. */
  function close(focus: boolean) {
    const draft = openApplication?.closing();
    const follow = followForm?.closing?.();
    const lostNote = privateNote?.closing();
    if (!draft && !follow && !lostNote) return false;
    const introduction = draft?.introduction;
    const kept: { id: string; label: string; words: string }[] = [];
    if (introduction !== undefined) {
      kept.push({ id: 'company-closed-introduction', words: introduction,
        label: draft!.unsettled ? 'Your introduction' : 'Your introduction (not saved)' });
    }
    if (follow?.reason !== undefined) {
      kept.push({ id: 'company-closed-reason', words: follow.reason,
        label: follow.unsettled ? 'Your reason for following' : 'Your reason for following (not saved)' });
    }
    if (follow?.address !== undefined) {
      kept.push({ id: 'company-closed-address', words: follow.address,
        label: follow.unsettled ? 'The page address you typed' : 'The page address you typed (not saved)' });
    }
    const gone = 'Kareero can no longer show this company';
    let message = '';
    let leaving = '';
    if (introduction !== undefined) {
      message = draft!.unsettled
        ? gone + ' and could not confirm whether your draft was saved. Copy your introduction now if you want to keep it. Then open this goal again. If the draft was saved, Saved drafts lists it.'
        : gone + '. Your introduction was not saved. Copy it now if you want to keep it. ' +
          (draft!.short ? 'Then close some programs and open this goal again.' : 'Then open this goal again.');
      leaving = draft!.unsettled
        ? 'This clears your introduction from this page. Any draft already saved stays in Saved drafts.'
        : 'Your introduction was not saved and will be cleared.';
      if (follow) {
        message += ' Your reason for following is kept here too, and was not saved.';
        leaving += ' Your reason for following will be cleared too.';
      }
    } else if (follow) {
      const both = follow.reason !== undefined && follow.address !== undefined;
      const named = both ? 'Your reason for following and the page address you typed'
        : follow.address !== undefined ? 'The page address you typed' : 'Your reason for following';
      const copied = both ? 'your reason and the page address you typed now if you want to keep them'
        : (follow.address !== undefined ? 'the page address you typed' : 'your reason')
          + ' now if you want to keep it';
      message = follow.unsettled
        ? `${gone} and could not confirm whether it was followed. Copy ${copied}. Then open this goal again. If the company was followed, Followed companies lists it.`
        : `${gone}. ${named} ${both ? 'were' : 'was'} not saved. Copy ${both ? 'them' : 'it'} now if you want to keep ${both ? 'them' : 'it'}. Then open this goal again.`;
      const cleared = both ? 'your reason and the page address'
        : follow.address !== undefined ? 'the page address you typed' : 'your reason';
      leaving = follow.unsettled
        ? `This clears ${cleared} from this page. If the company was followed, it stays followed.`
        : `${named} ${both ? 'were' : 'was'} not saved and will be cleared.`;
    } else if (draft) {
      // Without words, only a preparation was refused.
      message = 'Kareero cannot keep watch over your files right now, because the programs which are open use up what your computer allows. Close some programs, then open this goal again.';
    }
    if (lostNote) {
      const removed = lostNote === 'unsaved' ? 'Your unsaved private note was removed.'
        : 'Kareero could not confirm the change to your private note and removed what you typed from this page.';
      message = message ? message + ' ' + removed : gone + '. ' + removed + ' Open this goal again to continue.';
    }
    const { signal } = begin(`
      <section class="company-pane" aria-label="${draft ? 'Open application' : 'Saved company'}">
        <p id="company-closed-note" tabindex="-1" data-company-closed-note role="status" aria-atomic="true">${message}</p>
        ${kept.map(field => `<div class="field" data-company-closed-words>
          <label for="${field.id}">${field.label}</label>
          <textarea id="${field.id}" rows="8" readonly dir="auto" aria-describedby="company-closed-note"></textarea>
        </div>`).join('')}
        <section data-company-closed-discard aria-labelledby="company-closed-heading" hidden>
          <h3 id="company-closed-heading" tabindex="-1">${introduction !== undefined ? 'Leave this draft?' : 'Leave without saving?'}</h3>
          <p>${leaving}</p>
          <div class="actions">
            ${companyButton('Keep working', 'keep')}
            ${companyButton('Discard local changes', 'discard')}
          </div>
        </section>
      </section>`);
    const note = find('closed-note');
    for (const field of kept) host.querySelector<HTMLTextAreaElement>('#' + field.id)!.value = field.words;
    const selectWords = () => {
      const field = host.querySelector<HTMLTextAreaElement>('textarea');
      if (!field) { note.focus(); return; }
      field.focus();
      field.select();
    };
    const discard = find('closed-discard');
    let holding = kept.length > 0;
    const visit = {
      mayLeave() {
        if (disposed || !holding) return true;
        discard.hidden = false;
        host.querySelector<HTMLElement>('#company-closed-heading')!.focus();
        return false;
      },
    };
    followForm = visit;
    signal.addEventListener('abort', () => { if (followForm === visit) followForm = undefined; }, { once: true });
    listen('keep', signal, () => { discard.hidden = true; selectWords(); });
    listen('discard', signal, () => {
      holding = false;
      discard.hidden = true;
      for (const words of host.querySelectorAll('[data-company-closed-words]')) words.remove();
      const cleared = kept.length > 1 ? 'Your words were'
        : follow?.address !== undefined ? 'The page address you typed was'
          : follow ? 'Your reason was' : 'Your introduction was';
      note.textContent = cleared + ' cleared. Open this goal again to continue.';
      note.focus();
    });
    if (focus) selectWords();
    return true;
  }

  returnToList();
  return { mayLeave, close, dispose() { disposed = true; pane?.abort(); host.replaceChildren(); } };
}
