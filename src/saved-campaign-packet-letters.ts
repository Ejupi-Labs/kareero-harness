import { validLetterRevision, letterSlots } from './campaign-letter-draft';
import type { ReviewedLetterFile } from './campaign-letter-file';
import { appendLocalLetterBody, validFinishedFileParagraphs, validLocalLetterProjection } from './campaign-local-letter';
import type { MaterialOperation, MaterialReview } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import { boundedSavedPacketWire, exactSavedPacketValue, validSavedPacketCvReference,
  type SavedPacketCvReference } from './native-saved-campaign-packet-cv';
import { trimUnicodeWhitespace } from './unicode-whitespace';
import { focusWorkspaceControl } from './workspace-focus';

type LetterPin = {
  original: MaterialOperation; revisionId: string; ordinal: number; origin: MaterialOperation; document: SavedDocument;
};
type LetterItem = { status: 'saved' | 'unavailable'; pin: LetterPin };
type LetterList = { items: LetterItem[]; incomplete: boolean };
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
const safeSource = (value: unknown) => typeof value === 'string' && !!value && value === trimUnicodeWhitespace(value) &&
  [...value].length <= 200 && !/[\u0000\r\n\u0085\u2028\u2029]/u.test(value) && wellFormed(value);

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

function validFile(value: unknown, reference: SavedPacketCvReference, pin: LetterPin): value is ReviewedLetterFile {
  if (!keys(value, 'input', 'contents', 'filename', 'byteLength', 'contentDigest', 'reviewDigest') ||
      value.filename !== pin.document.filename || value.byteLength !== pin.document.byteLength ||
      value.contentDigest !== pin.document.contentDigest || value.reviewDigest !== pin.origin.reviewDigest) return false;
  const { campaignId, assessmentId, selection, source } = reference.packet.binding;
  if (!exactSavedPacketValue(value.input, { anchor: { vacancy: { kind: 'campaign', campaignId },
    assessment: assessmentId, selection, original: pin.original }, revisionId: pin.revisionId })) return false;
  const contents = value.contents;
  if (!object(contents) || !keys(contents, 'title', 'revision', 'facts', 'narrative',
    ...(Object.hasOwn(contents, 'localLetter') ? ['localLetter'] : [])) ||
    contents.title !== source.listingTitle || !safeText(contents.title, 2000) || !validLetterRevision(contents.revision, pin.original) ||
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
      safeText(contents.narrative.excerpt, 2400))) return false;
  if (!Object.hasOwn(contents, 'localLetter')) return true;
  const file = value as unknown as ReviewedLetterFile;
  const projection = file.contents.localLetter;
  const writer = projection?.letter;
  const segments = writer?.passages?.[1]?.segments;
  if (!Array.isArray(segments)) return false;
  const facts: MaterialReview['draft']['facts'] = [];
  for (const [index, retained] of file.contents.facts.entries()) {
    const segment = segments[index * 2 + 1];
    if (segment?.kind !== 'fact' || segment.id !== retained.id || segment.revision !== retained.revision ||
        segment.text !== retained.wording || (segment.factKind !== 'employment' && segment.factKind !== 'project') ||
        !safeSource(segment.source)) return false;
    facts.push({ id: retained.id, revision: retained.revision, kind: segment.factKind, contribution: retained.wording,
      source: segment.source, confirmedAt: '' });
  }
  const request = { campaignId, assessmentId, selection, operationId: pin.original.operationId,
    kind: 'letter' as const, language: writer!.language, facts: file.contents.facts, narrative: file.contents.narrative };
  const review: MaterialReview = { operation: pin.original, contentDigest: pin.document.contentDigest, state: 'saved',
    document: pin.document, draft: { request, source, eligibility: reference.packet.binding.eligibility, facts, paragraphs: [] } };
  if (!validLocalLetterProjection(projection, review)) return false;
  const wording = file.contents.revision.wording;
  if (projection.letter.version === 'v2') return validFinishedFileParagraphs(projection, wording);
  const body = [wording.opening, wording.motivation,
    ...projection.letter.passages.flatMap(passage => passage.segments.map(segment => segment.text)), wording.closing];
  return 1 + body.reduce((count, text) => count + (text ? text.split('\n').length : 0), 0) <= 64;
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
        if (!keys(reply, 'state', 'reference', 'items', 'incomplete') || reply.state !== 'listed' ||
            !exactSavedPacketValue(reply.reference, reference) || typeof reply.incomplete !== 'boolean' ||
            !Array.isArray(reply.items) || reply.items.length > 32) return null;
        const origins = new Set<string>(), versions = new Set<string>();
        const items: LetterItem[] = [];
        for (const item of reply.items) {
          if (!keys(item, 'status', 'pin') || (item.status !== 'saved' && item.status !== 'unavailable') || !validPin(item.pin) ||
              origins.has(item.pin.origin.operationId) || versions.has(item.pin.document.fileVersionId)) return null;
          origins.add(item.pin.origin.operationId); versions.add(item.pin.document.fileVersionId);
          items.push({ status: item.status, pin: structuredClone(item.pin) });
        }
        return { items, incomplete: reply.incomplete };
      } catch { return null; }
    },
    async open(reference: SavedPacketCvReference, pin: LetterPin): Promise<ReviewedLetterFile | null> {
      try {
        const reply = await send(reference, pin);
        return keys(reply, 'state', 'reference', 'pin', 'file') && reply.state === 'opened' &&
          exactSavedPacketValue(reply.reference, reference) && exactSavedPacketValue(reply.pin, pin) &&
          validFile(reply.file, reference, pin) ? structuredClone(reply.file) : null;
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
    // The packet is already hidden. This updates its return cue without
    // making a live announcement over the receipt.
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
    if (!active() || ticket !== sequence) return;
    pending = undefined;
    if (!result) {
      status.textContent = 'Saved letters could not be verified. Choose Find saved letters to try again.';
      return;
    }
    for (const { status: state, pin } of result.items) {
      const row = doc.createElement('li');
      const caption = `${pin.document.filename} · Revision ${pin.ordinal} · Version ${pin.document.fileVersionId}`;
      paragraph(row, 'Letter saved separately · Not attached');
      paragraph(row, caption);
      if (state === 'unavailable') paragraph(row, 'This recorded file is unavailable to open.');
      else {
        const open = action('Open letter', trigger => void show(pin, trigger));
        open.setAttribute('aria-label', 'Open letter · ' + caption);
        row.append(open);
      }
      list.append(row);
    }
    listStatus = result.incomplete ? 'Some saved letter evidence could not be verified. This list may be incomplete.'
      : result.items.length ? 'Saved letters are listed separately from this packet.' : 'No separate saved letters were found for this packet.';
    status.textContent = listStatus;
  }
  async function show(pin: LetterPin, opener: HTMLButtonElement) {
    const ticket = begin('open', opener), ownsFocus = checkpoint();
    closeDetail();
    status.textContent = 'Checking this saved letter…';
    const file = await read.open(reference, pin);
    if (!active() || ticket !== sequence || !list.contains(opener)) return;
    pending = undefined;
    if (!file) {
      status.textContent = 'This saved letter could not be verified. Choose Open letter to try again.';
      return;
    }
    const move = ownsFocus?.() === true;
    const title = doc.createElement('h4'); title.tabIndex = -1; title.id = id + '-opened';
    title.textContent = `${file.filename} · Revision ${pin.ordinal} · Version ${pin.document.fileVersionId}`;
    detail.setAttribute('aria-labelledby', title.id);
    const back = action('Back to saved letters', () => {
      ++sequence; closeDetail(); status.textContent = listStatus;
      focusWorkspaceControl(list.contains(opener) && opener.isConnected ? opener : heading);
    });
    detail.append(title, back);
    paragraph(detail, 'Letter saved separately · Not attached');
    paragraph(detail, file.contents.title);
    const source = reference.packet.binding.eligibility.vacancySourceIdentity;
    paragraph(detail, `Verified source: ${source.authority} · ${source.tenant} · Posting reference: ${source.postingId}`);
    const { wording } = file.contents.revision;
    if (file.contents.localLetter?.letter.version === 'v2') appendLocalLetterBody(detail, file.contents.localLetter, wording);
    else {
      const authored = (slot: keyof typeof letterSlots) => {
        if (!wording[slot]) return;
        const part = doc.createElement('h5'); part.textContent = letterSlots[slot];
        detail.append(part); paragraph(detail, wording[slot]);
      };
      authored('opening');
      authored('motivation');
      if (file.contents.localLetter) appendLocalLetterBody(detail, file.contents.localLetter);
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
    paragraph(detail, `${file.filename} · ${file.byteLength} bytes · SHA-256 ${file.contentDigest}`);
    status.textContent = '';
    detail.hidden = false;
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
