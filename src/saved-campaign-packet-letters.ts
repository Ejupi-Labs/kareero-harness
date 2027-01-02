import { validLetterRevision, letterSlots } from './campaign-letter-draft';
import { appendSignature, validContactDetails } from './document-lines';
import { appendLocalLetterBody, validReadLocalLetter } from './campaign-local-letter';
import { personalLetterNotice } from './personal-letter-delivery';
import type { ReviewedLetterFile } from './campaign-letter-file';
import type { MaterialOperation } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import { boundedSavedPacketWire, exactSavedPacketValue, validSavedPacketCvReference,
  type SavedPacketCvReference } from './native-saved-campaign-packet-cv';
import { trimUnicodeWhitespace } from './unicode-whitespace';
import { focusWorkspaceControl } from './workspace-focus';

type LetterPin = {
  original: MaterialOperation; revisionId: string; ordinal: number; origin: MaterialOperation; document: SavedDocument;
};
// A personal letter is one which Kareero cannot send.
type LetterItem = { status: 'saved' | 'unavailable'; personal?: true; pin: LetterPin };
type LetterList = { items: LetterItem[]; incomplete: boolean; unread?: true };
type ReadLetters = ReturnType<typeof createNativeSavedPacketLetters>;
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const keys = (value: unknown, ...expected: string[]): value is Record<string, unknown> =>
  object(value) && Object.keys(value).length === expected.length && expected.every(key => Object.hasOwn(value, key));
const digest = (value: unknown) => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
const operation = (value: unknown) => keys(value, 'operationId', 'reviewDigest') &&
  isGoalId(value.operationId) && digest(value.reviewDigest);
const wellFormed = (value: string) => !/\p{Cs}/u.test(value) &&
  [...value].every(scalar => (scalar.codePointAt(0)! & 0xffff) < 0xfffe);
const safeText = (value: unknown, limit: number) => typeof value === 'string' && !!trimUnicodeWhitespace(value) &&
  [...value].length <= limit && !/(?!\n)\p{Cc}/u.test(value) && wellFormed(value);

function validPin(value: unknown): value is LetterPin {
  if (!keys(value, 'original', 'revisionId', 'ordinal', 'origin', 'document') ||
      !operation(value.original) || !operation(value.origin) || !isGoalId(value.revisionId) ||
      typeof value.ordinal !== 'number' || !Number.isSafeInteger(value.ordinal) || value.ordinal < 1 ||
      !keys(value.document, 'fileVersionId', 'filename', 'format', 'interpretation', 'byteLength',
        'contentDigest', 'parentVersionId', 'duplicateOf')) return false;
  const document = value.document;
  return isGoalId(document.fileVersionId) && document.filename === 'Cover letter.docx' && document.format === 'docx' &&
    document.interpretation === 'document' && digest(document.contentDigest) &&
    typeof document.byteLength === 'number' && Number.isSafeInteger(document.byteLength) &&
    document.byteLength > 0 && document.byteLength <= 512 * 1024 && document.parentVersionId === null &&
    (document.duplicateOf === null || isGoalId(document.duplicateOf) && document.duplicateOf !== document.fileVersionId);
}

function validFile(value: unknown, reference: SavedPacketCvReference, pin: LetterPin,
  personal: boolean): value is ReviewedLetterFile {
  if (!keys(value, 'input', 'contents', 'filename', 'byteLength', 'contentDigest', 'reviewDigest') ||
      value.filename !== pin.document.filename || value.byteLength !== pin.document.byteLength ||
      value.contentDigest !== pin.document.contentDigest || value.reviewDigest !== pin.origin.reviewDigest) return false;
  const { campaignId, assessmentId, selection, source } = reference.packet.binding;
  if (!exactSavedPacketValue(value.input, { anchor: { vacancy: { kind: 'campaign', campaignId },
    assessment: assessmentId, selection, original: pin.original }, revisionId: pin.revisionId })) return false;
  const contents = value.contents;
  const signed = object(contents) && Object.hasOwn(contents, 'contactDetails');
  if (!keys(contents, 'title', 'revision', 'facts', 'narrative', ...personal ? ['localLetter'] : [],
      ...signed ? ['contactDetails'] : []) || signed && !validContactDetails(contents.contactDetails)) return false;
  return !(contents.title !== source.listingTitle || !safeText(contents.title, 2000) || !validLetterRevision(contents.revision, pin.original) ||
    contents.revision.id !== pin.revisionId || contents.revision.ordinal !== pin.ordinal ||
    !exactSavedPacketValue(contents.revision, {
      id: contents.revision.id, original: pin.original, parent: contents.revision.parent, ordinal: pin.ordinal,
      author: 'local_person', savedAt: contents.revision.savedAt, before: contents.revision.before,
      wording: contents.revision.wording, changedSlots: contents.revision.changedSlots,
    }) || !Array.isArray(contents.facts) || contents.facts.length > 32 ||
    !contents.facts.every(fact => keys(fact, 'id', 'revision', 'wording') && isGoalId(fact.id) &&
      isGoalId(fact.revision) && safeText(fact.wording, 2000)) ||
    new Set(contents.facts.map(fact => fact.id)).size !== contents.facts.length ||
    (!contents.facts.length && contents.narrative === null) ||
    !(contents.narrative === null || keys(contents.narrative, 'fileVersionId', 'contentDigest', 'excerpt') &&
      isGoalId(contents.narrative.fileVersionId) && digest(contents.narrative.contentDigest) &&
      safeText(contents.narrative.excerpt, 2400))) &&
    (!personal || validReadLocalLetter(contents.localLetter, contents.title,
      contents.facts as ReviewedLetterFile['contents']['facts'],
      contents.narrative as ReviewedLetterFile['contents']['narrative']));
}

export function createNativeSavedPacketLetters(call: Invoke) {
  async function send(reference: SavedPacketCvReference, pin?: LetterPin) {
    const input = pin ? { action: 'open', reference, pin } : { action: 'list', reference };
    if (!boundedSavedPacketWire({ input }, 512 * 1024) || !validSavedPacketCvReference(reference) ||
        reference.memberIndex !== 0 || reference.packet.binding.members.length !== 1 || pin && !validPin(pin)) return null;
    const reply = await waitForNativeResponse(call('read_saved_campaign_packet_letters', { input: structuredClone(input) }), 10_000);
    return boundedSavedPacketWire(reply, 1024 * 1024) ? reply : null;
  }
  return {
    async list(reference: SavedPacketCvReference): Promise<LetterList | null> {
      try {
        const reply = await send(reference);
        const unread = object(reply) && Object.hasOwn(reply, 'unread');
        if (!keys(reply, 'state', 'reference', 'items', 'incomplete', ...unread ? ['unread'] : []) ||
            reply.state !== 'listed' || unread && (reply.unread !== true || reply.incomplete !== true) ||
            !exactSavedPacketValue(reply.reference, reference) || typeof reply.incomplete !== 'boolean' ||
            !Array.isArray(reply.items) || reply.items.length > 32) return null;
        const origins = new Set<string>(), versions = new Set<string>();
        const items: LetterItem[] = [];
        for (const item of reply.items) {
          const personal = object(item) && Object.hasOwn(item, 'personal');
          if (!keys(item, 'status', 'pin', ...personal ? ['personal'] : []) || personal && item.personal !== true ||
              (item.status !== 'saved' && item.status !== 'unavailable') || !validPin(item.pin) ||
              origins.has(item.pin.origin.operationId) || versions.has(item.pin.document.fileVersionId)) return null;
          origins.add(item.pin.origin.operationId); versions.add(item.pin.document.fileVersionId);
          items.push({ status: item.status, pin: structuredClone(item.pin), ...personal ? { personal: true as const } : {} });
        }
        return { items, incomplete: reply.incomplete, ...unread ? { unread: true as const } : {} };
      } catch { return null; }
    },
    async open(reference: SavedPacketCvReference, pin: LetterPin, personal = false): Promise<ReviewedLetterFile | null> {
      try {
        const reply = await send(reference, pin);
        return keys(reply, 'state', 'reference', 'pin', 'file') && reply.state === 'opened' &&
          exactSavedPacketValue(reply.reference, reference) && exactSavedPacketValue(reply.pin, pin) &&
          validFile(reply.file, reference, pin, personal) ? structuredClone(reply.file) : null;
      } catch { return null; }
    },
  };
}

export function savedPacketLettersPanel(doc: Document, id: string, reference: SavedPacketCvReference,
  read: ReadLetters, current: () => boolean, checkpoint: () => (() => boolean) | undefined) {
  const panel = doc.createElement('section');
  const heading = doc.createElement('h3');
  heading.id = id; heading.tabIndex = -1; heading.textContent = 'Saved letters';
  panel.setAttribute('aria-labelledby', id);
  const status = doc.createElement('p');
  status.setAttribute('role', 'status'); status.setAttribute('aria-atomic', 'true');
  const list = doc.createElement('ul'), detail = doc.createElement('section');
  const action = (label: string, activate: (control: HTMLButtonElement) => void) => {
    const control = doc.createElement('button');
    control.type = 'button'; control.className = 'button button-secondary'; control.textContent = label;
    control.onkeydown = event => {
      if (event.key === 'Enter' && event.repeat) event.preventDefault();
    };
    control.onclick = () => {
      if (active() && pending?.trigger !== control && panel.contains(control) && !control.closest('[hidden], [inert]')) activate(control);
    };
    return control;
  };
  const paragraph = (parent: HTMLElement, value: string) => {
    const text = doc.createElement('p');
    text.dir = 'auto'; text.style.whiteSpace = 'pre-wrap'; text.style.overflowWrap = 'anywhere';
    text.textContent = value; parent.append(text);
  };
  let sequence = 0, disposed = false;
  let pending: { trigger: HTMLButtonElement; kind: 'find' | 'open'; restore(): void } | undefined;
  let listStatus = '';
  const active = () => !disposed && panel.isConnected && !panel.closest('[hidden], [inert]') && current();
  function closeDetail() {
    detail.replaceChildren(); detail.hidden = true; list.hidden = false;
  }

  function rememberCompletedView() {
    const rows = Array.from(list.childNodes), contents = Array.from(detail.childNodes);
    const listHidden = list.hidden, detailHidden = detail.hidden;
    return () => {
      // Reconnect only the nodes the lookup removed. In particular, keep a
      // pending Open button and its original row if they are still connected.
      if (list.childNodes.length !== rows.length || rows.some((node, index) => list.childNodes[index] !== node))
        list.replaceChildren(...rows);
      if (detail.childNodes.length !== contents.length || contents.some((node, index) => detail.childNodes[index] !== node))
        detail.replaceChildren(...contents);
      list.hidden = listHidden;
      detail.hidden = detailHidden;
    };
  }

  function begin(kind: 'find' | 'open', trigger: HTMLButtonElement) {
    const restore = pending?.restore ?? rememberCompletedView();
    pending = { trigger, kind, restore };
    return ++sequence;
  }

  function retirePending() {
    if (!pending || disposed) return;
    const { kind, restore } = pending;
    pending = undefined;
    ++sequence;
    // The person cannot use this reader now, or a receipt is about to cover it.
    // Leave the cue which they read on return.
    restore();
    status.textContent = kind === 'find'
      ? 'Looking for saved letters was interrupted. Choose Find saved letters again.'
      : 'Opening the saved letter was interrupted. Choose Open letter again.';
  }

  async function find(trigger: HTMLButtonElement) {
    const ticket = begin('find', trigger);
    closeDetail(); list.replaceChildren();
    status.textContent = 'Looking for letters saved separately…';
    const result = await read.list(reference);
    if (ticket !== sequence) return;
    if (!active()) return retirePending();
    pending = undefined;
    if (!result) {
      status.textContent = 'Saved letters could not be verified. Choose Find saved letters to try again.';
      return;
    }
    for (const { status: state, personal, pin } of result.items) {
      const row = doc.createElement('li');
      const caption = `${pin.document.filename} · Revision ${pin.ordinal} · Version ${pin.document.fileVersionId}`;
      paragraph(row, `${personal ? 'Personal letter' : 'Letter'} saved separately · Not attached`);
      if (personal) paragraph(row, personalLetterNotice);
      paragraph(row, caption);
      if (state === 'unavailable') paragraph(row, 'This recorded file is unavailable to open.');
      else {
        const name = personal ? 'Open personal letter' : 'Open letter';
        const open = action(name, trigger => void show(pin, !!personal, trigger));
        open.setAttribute('aria-label', `${name} · ${caption}`);
        row.append(open);
      }
      list.append(row);
    }
    listStatus = result.unread ? 'Kareero ran out of time before it read every saved letter, so this list is incomplete. Choose Find saved letters to try again.'
      : result.incomplete ? 'Some saved letter evidence could not be verified. This list may be incomplete.'
      : result.items.length ? 'Saved letters are listed separately from this packet.' : 'No separate saved letters were found for this packet.';
    status.textContent = listStatus;
  }
  async function show(pin: LetterPin, personal: boolean, opener: HTMLButtonElement) {
    const ticket = begin('open', opener), ownsFocus = checkpoint();
    closeDetail();
    status.textContent = 'Checking this saved letter…';
    const file = await read.open(reference, pin, personal);
    if (ticket !== sequence) return;
    if (!active() || !list.contains(opener)) return retirePending();
    pending = undefined;
    if (!file) {
      status.textContent = 'This saved letter could not be verified. Choose Open letter to try again.';
      return;
    }
    const move = ownsFocus?.() === true;
    const title = doc.createElement('h4'); title.tabIndex = -1; title.id = id + '-opened';
    title.style.overflowWrap = 'anywhere';
    title.textContent = `${file.filename} · Revision ${pin.ordinal} · Version ${pin.document.fileVersionId}`;
    detail.setAttribute('aria-labelledby', title.id);
    const back = action('Back to saved letters', () => {
      ++sequence; closeDetail(); status.textContent = listStatus;
      focusWorkspaceControl(list.contains(opener) && opener.isConnected ? opener : heading);
    });
    detail.append(title, back);
    paragraph(detail, `${personal ? 'Personal letter' : 'Letter'} saved separately · Not attached`);
    if (personal) paragraph(detail, personalLetterNotice);
    paragraph(detail, file.contents.title);
    const source = reference.packet.binding.eligibility.vacancySourceIdentity;
    paragraph(detail, `Verified source: ${source.authority} · ${source.tenant} · Posting reference: ${source.postingId}`);
    const { wording } = file.contents.revision;
    const authored = (slot: keyof typeof letterSlots) => {
      if (!wording[slot]) return;
      const part = doc.createElement('h5'); part.textContent = letterSlots[slot];
      detail.append(part); paragraph(detail, wording[slot]);
    };
    // The same order as the file: a finished personal letter places the person's own words itself.
    const local = file.contents.localLetter;
    if (local?.letter.version === 'v2') appendLocalLetterBody(detail, local, wording);
    else {
      authored('opening');
      authored('motivation');
      if (local) appendLocalLetterBody(detail, local);
      else {
        if (file.contents.narrative) {
          const narrative = file.contents.narrative;
          paragraph(detail, `Selected narrative · Version ${narrative.fileVersionId} · SHA-256 ${narrative.contentDigest}`);
          paragraph(detail, narrative.excerpt);
        }
        for (const fact of file.contents.facts) {
          paragraph(detail, `Confirmed fact · ${fact.id} · Revision ${fact.revision}`);
          paragraph(detail, fact.wording);
        }
      }
      authored('closing');
    }
    appendSignature(detail, file.contents.contactDetails);
    paragraph(detail, `${file.filename} · ${file.byteLength} bytes · SHA-256 ${file.contentDigest}`);
    detail.hidden = false;
    // Focus on the opened title says what opened. A person who moved on hears where it is instead.
    status.textContent = move ? '' : `The saved letter is open below this list: ${title.textContent}.`;
    if (move) { list.hidden = true; focusWorkspaceControl(title); }
  }
  const finder = action('Find saved letters', trigger => void find(trigger));
  closeDetail();
  panel.append(heading, finder, status, list, detail);
  return {
    panel, finder, retirePending,
    dispose() { disposed = true; pending = undefined; closeDetail(); list.replaceChildren(); },
  };
}
