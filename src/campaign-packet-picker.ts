import type { ContactAccess } from './document-contact-notices';
import type { GraphicalFileReference } from './campaign-cv-graphical-action';
import { invoke } from '@tauri-apps/api/core';
import type { PacketContext, PacketReceipt } from './campaign-document-packet';
import type { LetterHistoryAnchor } from './campaign-reviewed-material';
import { isGoalId, type Invoke } from './local-goals';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
import { captureDocumentScroll } from './document-recovery-feedback';
import { watchPacketReading } from './campaign-packet-reading';
import { focusWorkspaceControl } from './workspace-focus';
import type { OpenCareerProfile, AppStatusPublication } from './campaign-cv-wording-editor';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import type { WritingPreferenceAccess } from './writing-preference-view-contract';

import { approveAdoption, object, reviewAdoption, sameIdentity, samePublication, sameRow, sameSelection,
  type PacketEntryTarget, type PacketRow, type PantaPacketRow, type PacketPublication, type PublicationIdentity } from './campaign-packet-row';

type Candidate = {
  campaignId?: string; contextId?: string; sourceKind?: 'panta_local'; assessmentId: string; candidateDigest: string; title: string; organization: string | null;
  officialIdentity: PublicationIdentity;
};
type MountDelivery = (host: HTMLElement, receipt: PacketReceipt, back: () => void) => { dispose(): void };
type Options = WritingPreferenceAccess & { cvDraftWorkspace?: CvDraftWorkspace; correctSource?: OpenCareerProfile; mountDelivery?: MountDelivery; goalId: string; goalTitle?: string; target?: PacketEntryTarget; onBack: () => void; onLetterHistory?: (anchor: LetterHistoryAnchor) => void; onGraphicalHistory?: (file: GraphicalFileReference) => void; onReviewEmail?: (packet: PacketReceipt) => void; onImportCv?: (returned: () => void) => void; contactDetails?: ContactAccess; announce: (message: string) => void; appStatus?: HTMLElement; appStatusPublication?: () => AppStatusPublication | undefined; call?: Invoke };

function digest(value: unknown): value is string {
  return typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
}
function text(value: unknown, limit: number): value is string {
  return typeof value === 'string' && value.trim().length > 0 && value.length <= limit && !/[\p{Cc}\p{Cs}]/u.test(value);
}
function officialIdentity(value: unknown): value is PublicationIdentity {
  return object(value) && text(value.authority, 64) && text(value.tenant, 200) && text(value.postingId, 200);
}
function candidate(value: unknown): value is Candidate {
  return object(value) && ((isGoalId(value.campaignId) && value.contextId === undefined && value.sourceKind === undefined)
    || (value.sourceKind === 'panta_local' && isGoalId(value.contextId) && value.campaignId === undefined)) && isGoalId(value.assessmentId)
    && digest(value.candidateDigest) && text(value.title, 2000) && officialIdentity(value.officialIdentity)
    && (value.organization === null || text(value.organization, 2000));
}
function context(reply: unknown, goalId: string, selected: Candidate): PacketContext | null {
  if (!object(reply) || reply.version !== 1 || reply.status !== 'adopted' || reply.goalId !== goalId
      || reply.campaignId !== selected.campaignId || reply.contextId !== selected.contextId || reply.sourceKind !== selected.sourceKind || reply.assessmentId !== selected.assessmentId
      || reply.candidateDigest !== selected.candidateDigest || !object(reply.selection) || !object(reply.eligibility)) return null;
  const identity = reply.eligibility.vacancySourceIdentity;
  if (!sameIdentity(identity, selected.officialIdentity)) return null;
  const { selection } = reply;
  const { vacancyId, postingIndex, revision } = selection;
  if (selection.goalId !== goalId || vacancyId !== reply.vacancyId || !text(vacancyId, 200) || !digest(revision)
      || (postingIndex !== null && (typeof postingIndex !== 'number' || !Number.isSafeInteger(postingIndex) || postingIndex < 0))) return null;
  return { ...(selected.campaignId ? {campaignId:selected.campaignId} : {pantaContextId:selected.contextId}), assessmentId: selected.assessmentId, selection: { goalId, vacancyId, postingIndex, revision } };
}

// Only the adoption response can own the letter source. Missing or invalid
// evidence leaves the existing packet routes available without a source check.
function adoptedLetterPublication(view: unknown, selected: PacketContext, identity: PublicationIdentity): PacketPublication | undefined {
  if (!object(view) || !object(view.eligibility) || view.eligibility.goalId !== selected.selection.goalId ||
      view.eligibility.assessmentId !== selected.assessmentId ||
      !sameIdentity(view.eligibility.vacancySourceIdentity, identity)) return;
  const observation = view.eligibility.observationRevision;
  if (!object(observation) || !sameIdentity(observation.identity, identity) || !isGoalId(observation.verificationId) ||
      !digest(observation.responseSha256) || !digest(observation.contentSha256) || !digest(observation.textSha256)) return;
  return { identity: { authority: identity.authority, tenant: identity.tenant, postingId: identity.postingId },
    verificationId: observation.verificationId, responseSha256: observation.responseSha256,
    contentSha256: observation.contentSha256, textSha256: observation.textSha256 };
}

function sameRetainedPanta(view: unknown, row: PantaPacketRow) {
  return object(view) && view.version === 1 && view.sourceKind === 'panta_local'
    && view.campaignId === undefined && view.goalId === row.goalId
    && view.contextId === row.contextId && view.assessmentId === row.assessmentId
    && view.vacancyId === row.selection.vacancyId && sameSelection(view.selection, row.selection)
    && sameIdentity(view.officialIdentity, row.observation.identity) && object(view.eligibility)
    && view.eligibility.goalId === row.goalId && view.eligibility.assessmentId === row.assessmentId
    && sameIdentity(view.eligibility.vacancySourceIdentity, row.observation.identity)
    && samePublication(view.eligibility.observationRevision, row.observation);
}

function pantaEntry(view: unknown, selected: PacketContext, identity: PublicationIdentity): PantaPacketRow | undefined {
  if (!selected.pantaContextId || !object(view) || !object(view.eligibility)) return;
  const observation = view.eligibility.observationRevision;
  if (!object(observation) || !sameIdentity(observation.identity, identity) || !isGoalId(observation.verificationId) ||
      !digest(observation.responseSha256) || !digest(observation.contentSha256) || !digest(observation.textSha256)) return;
  return {
    sourceKind: 'panta_local', goalId: selected.selection.goalId, contextId: selected.pantaContextId,
    assessmentId: selected.assessmentId, selection: selected.selection,
    observation: { identity, verificationId: observation.verificationId, responseSha256: observation.responseSha256,
      contentSha256: observation.contentSha256, textSha256: observation.textSha256 },
  };
}

export function mountCampaignPacketPicker(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  const call = options.call ?? invoke;
  const action = (label: string, click: () => void) => {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    control.addEventListener('click', () => {
      if (live(control) && !control.disabled && control.getAttribute('aria-disabled') !== 'true') click();
    });
    control.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    });
    return control;
  };
  const section = doc.createElement('section');
  section.className = 'detail campaign-packet-picker';
  const reading = watchPacketReading(section);
  const heading = doc.createElement('h1');
  heading.textContent = 'Campaign document packet';
  heading.tabIndex = -1;
  const status = doc.createElement('p');
  const list = doc.createElement('ul');
  const more = action('More eligible assessments', () => void load(cursor));
  const refresh = action(options.target ? 'Check selected assessment' : 'Refresh assessments', () => {
    if (!options.target && !busy) {
      const active = doc.activeElement;
      // A full refresh will replace the previous list. Preserve a connected
      // focus anchor before that read, but never reclaim a later reader.
      if (active instanceof HTMLButtonElement && list.contains(active) && current() &&
          !active.closest('[hidden], [inert], [aria-hidden="true"]') &&
          doc.getSelection()?.isCollapsed !== false && reading.checkpoint()()) {
        refresh.focus({ preventScroll: true });
      }
    }
    void read();
  });
  section.append(heading, status, list, more, refresh, action(options.target ? 'Back to candidates' : 'Back to agent session', options.onBack));
  let packet: ReturnType<typeof createNativeCampaignPacket> | null = null;
  let delivery: ReturnType<MountDelivery> | null = null;
  let cursor: string | null = null;
  let busy = false;
  let disposed = false;
  const retired = new WeakSet<HTMLButtonElement>();
  const seen = new Set<string>();
  const cursors = new Set<string>();
  const current = () => !disposed && section.isConnected && host.contains(section);
  const live = (control: HTMLButtonElement) => current() && section.contains(control) && !retired.has(control) &&
    !control.closest('[hidden], [inert], [aria-hidden="true"]');
  function captionRow(assessmentId: string, value: string) {
    const line = doc.createElement('li');
    line.className = 'campaign-publication-row';
    line.dataset.focusContext = '';
    const caption = doc.createElement('p');
    caption.className = 'campaign-publication-caption';
    caption.id = 'campaign-publication-' + assessmentId;
    caption.textContent = value;
    caption.dataset.focusIdentity = '';
    line.append(caption);
    return { line, caption };
  }
  function describe(control: HTMLButtonElement, caption: HTMLElement) {
    control.setAttribute('aria-describedby', caption.id);
  }
  function draw(message: string) {
    status.textContent = message;
    more.hidden = cursor === null;
    for (const control of [refresh, more, ...list.querySelectorAll('button')]) {
      if (busy || retired.has(control)) control.setAttribute('aria-disabled', 'true');
      else control.removeAttribute('aria-disabled');
    }
    options.announce(message);
  }
  function read() {
    const target = options.target;
    return target ? 'contextId' in target ? loadSelectedPanta(target) : loadSelected(target) : load(null);
  }

  async function lookupPanta(row: PantaPacketRow) {
    const { goalId, contextId, assessmentId } = row;
    const reply = await call('manage_goal_packet_candidate', { input: { version: 1, action: 'get_panta', goalId, contextId, assessmentId } });
    if (!object(reply) || reply.status !== 'candidate' || !candidate(reply) || !sameRetainedPanta(reply, row)) throw new Error();
    return reply;
  }

  async function loadSelectedPanta(row: PantaPacketRow) {
    if (busy) return;
    list.replaceChildren();
    busy = true;
    draw('Checking the saved Panta vacancy…');
    try {
      const { goalId, contextId, assessmentId } = row;
      if (goalId !== options.goalId || ![goalId, contextId, assessmentId].every(isGoalId)) throw new Error();
      const { selection, observation } = row;
      if (selection.goalId !== goalId || !text(selection.vacancyId, 200) || !digest(selection.revision)
          || !officialIdentity(observation.identity) || !isGoalId(observation.verificationId)
          || ![observation.responseSha256, observation.contentSha256, observation.textSha256].every(digest)) throw new Error();
      const reply = await lookupPanta(row);
      if (!current()) return;
      const identity = reply.officialIdentity;
      const { line, caption } = captionRow(assessmentId, [reply.title, reply.organization,
        `Panta · ${identity.authority} / ${identity.tenant} / ${identity.postingId}`].filter(Boolean).join(' · '));
      const open = action('Review documents for this vacancy', () => void adopt(reply, open));
      describe(open, caption);
      line.append(open);
      list.append(line);
      busy = false;
      draw('Current saved Panta vacancy.');
    } catch {
      if (!current()) return;
      busy = false;
      draw('This saved Panta vacancy cannot be confirmed for editing. Return to the shortlist to check again or open its earlier review in Document review history.');
    }
  }
  async function loadSelected(row: PacketRow) {
    if (busy) return;
    list.replaceChildren();
    busy = true;
    draw('Checking the selected assessment…');
    try {
      if (row.goalId !== options.goalId || ![row.goalId, row.campaignId, row.assessmentId].every(isGoalId)) throw new Error();
      const reply = await call('manage_goal_packet_candidate', { input: { version: 1, action: 'get', ...row } });
      if (!current()) return;
      if (!object(reply) || reply.version !== 1 || !sameRow(reply, row) || !text(reply.title, 2000)
          || (reply.organization !== null && !text(reply.organization, 2000)) || !officialIdentity(reply.officialIdentity)) throw new Error();
      const identity = reply.officialIdentity;
      const { line, caption } = captionRow(row.assessmentId, [reply.title, reply.organization,
        [identity.authority, identity.tenant, identity.postingId].join(' / ')].filter(Boolean).join(' · '));
      if (reply.status === 'candidate' && candidate(reply)) {
        const open = action('Review documents for this vacancy', () => void adopt(reply, open));
        describe(open, caption);
        line.append(open);
        list.append(line);
        busy = false; draw('Current eligible assessment.');
      } else if (reply.status === 'adoption_required' && reply.candidateDigest === null) {
        const review = action('Review adoption of this vacancy', () => void startAdoptionReview(row, identity, review, caption));
        describe(review, caption);
        line.append(review); list.append(line);
        busy = false; draw('This assessment authorized evaluation only. Adoption requires a separate approval.');
      } else { throw new Error(); }
    } catch {
      if (!current()) return;
      busy = false; draw('This assessment is unavailable or no longer eligible for this goal.');
    }
  }
  function adoptionUnavailable(message: string, control: HTMLButtonElement, ownsView: boolean) {
    retired.add(control);
    if (ownsView) list.replaceChildren();
    busy = false;
    draw(message);
    if (ownsView) focusWorkspaceControl(refresh);
  }

  async function startAdoptionReview(row: PacketRow, identity: PublicationIdentity, control: HTMLButtonElement, caption: HTMLElement) {
    if (busy || !live(control)) return;
    const owns = reading.checkpoint();
    busy = true;
    draw('Preparing the local adoption review…');
    try {
      const reviewed = await reviewAdoption(call, row, identity);
      if (!live(control)) return;
      if (!owns()) {
        busy = false;
        draw('Choose Review adoption again when you are ready to review the selected assessment.');
        return;
      }
      const approve = action('Approve adoption', () => void confirmAdoption(row, reviewed, approve));
      describe(approve, caption);
      retired.add(control);
      control.replaceWith(approve);
      busy = false;
      draw('Adopt this assessed vacancy for document preparation until ' + new Date(reviewed.expiresAt * 1000).toUTCString() + '.');
      focusWorkspaceControl(approve, caption.parentElement);
    } catch {
      if (live(control)) adoptionUnavailable('The adoption review is unavailable. Check the selected assessment again.', control, owns());
    }
  }

  async function confirmAdoption(row: PacketRow, reviewed: Awaited<ReturnType<typeof reviewAdoption>>, control: HTMLButtonElement) {
    if (busy || !live(control)) return;
    const owns = reading.checkpoint();
    busy = true;
    draw('Recording adoption…');
    try {
      await approveAdoption(call, row, reviewed);
      if (!live(control)) return;
      if (!owns()) {
        adoptionUnavailable('Adoption was recorded. Check the selected assessment to reopen its current state.', control, false);
        return;
      }
      busy = false;
      retired.add(control);
      await loadSelected(row);
    } catch {
      if (live(control)) adoptionUnavailable('Adoption could not be confirmed. Check the selected assessment to reopen its current state.', control, owns());
    }
  }

  async function load(before: string | null) {
    if (busy) return;
    busy = true;
    draw('Reading eligible assessments…');
    try {
      const reply = await call('manage_goal_packet_candidate', { input: { version: 1, action: 'list', goalId: options.goalId, before } });
      if (!current()) return;
      if (!object(reply) || reply.version !== 1 || reply.status !== 'candidates' || reply.goalId !== options.goalId
          || !Array.isArray(reply.candidates) || reply.candidates.length > 20 || !reply.candidates.every(candidate)
          || (reply.nextBefore !== null && (!isGoalId(reply.nextBefore) || (before !== null && cursors.has(reply.nextBefore))))) throw new Error();
      const ids = reply.candidates.map(item => item.assessmentId);
      if (new Set(ids).size !== ids.length || (before !== null && ids.some(id => seen.has(id)))) throw new Error();
      if (before === null && list.childElementCount && reading.isReading()) {
        // Preserve the text being read but retire its old actions. This
        // response must never replace that text after the person releases it.
        for (const control of list.querySelectorAll('button')) retired.add(control);
        cursor = null;
        busy = false;
        draw('Refresh assessments again when you are ready to read the current choices.');
        return;
      }
      if (before === null) { list.replaceChildren(); seen.clear(); cursors.clear(); }
      for (const item of reply.candidates) {
        seen.add(item.assessmentId);
        const row = doc.createElement('li');
        const { authority, tenant, postingId } = item.officialIdentity;
        const label = [item.title, item.organization, `Publication ${authority} / ${tenant} / ${postingId}`].filter(Boolean).join(' · ');
        const control = action(label, () => void adopt(item, control));
        row.append(control);
        list.append(row);
      }
      cursor = reply.nextBefore;
      if (cursor) cursors.add(cursor);
      busy = false;
      draw(seen.size > 0 ? 'Choose an assessed vacancy to review its documents.'
        : cursor ? 'No eligible assessments on this page.' : 'No eligible assessments for this goal.');
    } catch {
      if (!current()) return;
      busy = false;
      draw('Could not read the eligible assessments.');
    }
  }
  async function adopt(item: Candidate, control: HTMLButtonElement) {
    if (busy || !live(control)) return;
    const retained = options.target && 'contextId' in options.target ? options.target : undefined;
    const panta = item.sourceKind === 'panta_local';
    const owns = reading.checkpoint();
    busy = true;
    draw('Checking the selected assessment…');
    let selected: PacketContext | null = null;
    let activePanta: PantaPacketRow | undefined;
    let letterPublication: PacketPublication | undefined;
    try {
      const { campaignId, contextId, assessmentId, candidateDigest } = item;
      const reply = await call('manage_goal_packet_candidate', {
        input: campaignId ? { version: 1, action: 'adopt', goalId: options.goalId, campaignId, assessmentId, candidateDigest }
          : { version:1, action:'adopt_panta', goalId:options.goalId, contextId, assessmentId, candidateDigest },
      });
      selected = context(reply, options.goalId, item);
      if (selected) letterPublication = adoptedLetterPublication(reply, selected, item.officialIdentity);
      if (panta && selected) {
        activePanta = retained ?? pantaEntry(reply, selected, item.officialIdentity);
        if (!activePanta || !sameRetainedPanta(reply, activePanta)) selected = null;
      }
    } catch { /* No correlated selection was received. */ }
    if (!live(control)) return;
    busy = false;
    const ownsView = owns();
    const laterScroll = ownsView ? undefined : captureDocumentScroll(doc);
    if (!selected) {
      if (options.target) {
        retired.add(control);
        if (ownsView) list.replaceChildren();
      }
      draw('Could not confirm this assessment. Check its current eligibility before choosing again.');
      if (ownsView) (options.target ? refresh : control).focus();
      laterScroll?.restore();
      return;
    }
    if (!ownsView) {
      draw(panta ? 'Current saved Panta vacancy. Choose it again to review its documents.'
        : 'Current eligible assessment. Choose it again to review its documents.');
      laterScroll?.restore();
      return;
    }
    const currentPanta = activePanta;
    const next = createNativeCampaignPacket({
      context: selected, goalTitle: options.goalTitle, onLetterHistory: options.onLetterHistory,
      onGraphicalHistory: options.onGraphicalHistory && (file => {
        if (!disposed && packet === next && !delivery && file.goalId === options.goalId) options.onGraphicalHistory?.(file);
      }),
      writingPreferences: options.writingPreferences, onWritingCareerProfile: options.onWritingCareerProfile,
      announce: options.announce, appStatus: options.appStatus, appStatusPublication: options.appStatusPublication, onReviewEmail: options.onReviewEmail, onImportCv: options.onImportCv, contactDetails: options.contactDetails, cvDraftWorkspace: options.cvDraftWorkspace, correctSource: options.correctSource, call,
      publication: currentPanta?.observation, letterPublication,
      checkPrepareMaterial: currentPanta ? async () => (await lookupPanta(currentPanta)).candidateDigest === item.candidateDigest : undefined,
      onReviewDelivery: selected.campaignId && options.mountDelivery ? receipt => {
        if (disposed || !packet || delivery) return;
        packet.unmount();
        delivery = options.mountDelivery!(host, receipt, () => {
          delivery?.dispose();
          delivery = null;
          packet?.mount(host);
          host.querySelector<HTMLElement>('[data-packet-focus="review-delivery"]')?.focus();
        });
      } : undefined,
      onBack: () => {
        if (disposed || !packet || !host.isConnected || host.contains(section)) return;
        const ownedFocus = doc.hasFocus() && host.contains(doc.activeElement);
        packet.dispose();
        packet = null;
        host.replaceChildren(section);
        draw(options.target ? panta ? 'Current saved Panta vacancy.' : 'Current eligible assessment.'
          : 'Choose an assessed vacancy to review its documents.');
        if (ownedFocus && live(control)) focusWorkspaceControl(control, control.closest<HTMLElement>('[data-focus-context]'));
      },
    });
    packet = next;
    host.replaceChildren();
    packet.mount(host);
  }
  host.replaceChildren(section);
  heading.focus();
  void read();
  return { dispose() { disposed = true; reading.dispose(); delivery?.dispose(); packet?.dispose(); host.replaceChildren(); } };
}
