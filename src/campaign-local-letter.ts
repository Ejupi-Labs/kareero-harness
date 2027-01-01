import './campaign-letter-direction.css';
import type { MaterialReview, MaterialRequest } from './campaign-reviewed-material';
import { letterSlots, type LetterSlot, type LetterWording } from './campaign-letter-draft';
import type { WritingLanguage, WritingPreferenceAdapter } from './writing-preference-view-contract';
import { writingRevisionIdentity } from './writing-preference-command-reply';

type WriterVersion = 'v1' | 'v2';
export type LocalLetterIntent = { version: WriterVersion; expected: string };
export type PublicDirection =
  | { state: 'verified_empty' }
  | { state: 'withdrawn'; sourceReference: string }
  | { state: 'language_excluded' | 'unsupported_direction' | 'applied'; sourceReference: string; languages: WritingLanguage[] };
export type LocalLetterExpected = { intent: LocalLetterIntent; direction: PublicDirection };
export type LocalLetterRecovery = { status: 'found'; review: MaterialReview } | { status: 'absent' };
type Segment =
  | { kind: 'generated'; text: string }
  | { kind: 'fact'; id: string; revision: string; factKind: 'employment' | 'project'; source: string; text: string }
  | { kind: 'narrative'; fileVersionId: string; contentDigest: string; text: string };
export type LocalLetter = {
  version: WriterVersion; language: WritingLanguage; style: 'regular' | 'short_sentences';
  applicability: PublicDirection['state']; role: string;
  passages: [{ slot: 'application'; segments: Segment[] }, { slot: 'evidence'; segments: Segment[] }];
};
export type LocalLetterProjection = { letter: LocalLetter; direction: PublicDirection };

const exact = (value: unknown, keys: string[]): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value) &&
    Reflect.ownKeys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
const hash = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
const writerVersion = (value: unknown): value is WriterVersion => value === 'v1' || value === 'v2';
export function localLetterLanguage(value: string): value is WritingLanguage { return value === 'it' || value === 'fr-CH'; }
function validLanguages(value: unknown): value is WritingLanguage[] {
  return Array.isArray(value) && ((value.length === 1 && localLetterLanguage(value[0])) ||
    (value.length === 2 && value[0] === 'it' && value[1] === 'fr-CH'));
}
function validDirection(value: unknown, language: WritingLanguage): value is PublicDirection {
  if (exact(value, ['state']) && value.state === 'verified_empty') return true;
  if (exact(value, ['state','sourceReference']) && value.state === 'withdrawn')
    return !!writingRevisionIdentity(value.sourceReference);
  return exact(value, ['state','sourceReference','languages']) && !!writingRevisionIdentity(value.sourceReference) &&
    validLanguages(value.languages) && (value.state === 'language_excluded' ? !value.languages.includes(language) :
      (value.state === 'applied' || value.state === 'unsupported_direction') && value.languages.includes(language));
}
export function localLetterExpected(value: unknown, request: MaterialRequest): value is LocalLetterExpected {
  return request.kind === 'letter' && !!request.campaignId && request.pantaContextId === undefined &&
    !!request.operationId && request.facts.length > 0 && localLetterLanguage(request.language) &&
    exact(value, ['intent','direction']) && exact(value.intent, ['version','expected']) &&
    writerVersion(value.intent.version) && hash(value.intent.expected) && validDirection(value.direction, request.language);
}
export function localLetterRecovery(value: unknown): value is LocalLetterRecovery {
  return exact(value, ['status']) && value.status === 'absent' ||
    exact(value, ['status','review']) && value.status === 'found' && !!value.review &&
    typeof value.review === 'object' && !Array.isArray(value.review);
}
const generated = (segment: unknown): segment is Segment & { kind: 'generated' } =>
  exact(segment, ['kind','text']) && segment.kind === 'generated' && typeof segment.text === 'string' &&
    segment.text.trim().length > 0 && [...segment.text].length <= 4000 &&
    !/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\uD800-\uDFFF]/u.test(segment.text);
export function validLocalLetterProjection(value: unknown, review: MaterialReview): value is LocalLetterProjection {
  const { request, source, facts } = review.draft;
  if (request.kind !== 'letter' || !request.campaignId || request.pantaContextId !== undefined ||
    !request.operationId || !facts.length || !localLetterLanguage(request.language)) return false;
  return validProjection(value, request.language, source.listingTitle,
    facts.map((fact, i) => ({ ...fact, chosen: request.facts[i].wording })), request.narrative);
}

/** A retained personal letter read back without its draft: check its shape, and that it
    holds exactly the role, chosen facts and excerpt which its file states. */
export function validReadLocalLetter(value: unknown, role: string, facts: MaterialRequest['facts'],
  narrative: MaterialRequest['narrative']): value is LocalLetterProjection {
  const language = exact(value, ['letter','direction']) && (value.letter as { language?: unknown } | null)?.language;
  return typeof language === 'string' && localLetterLanguage(language) && facts.length > 0 &&
    validProjection(value, language, role,
      facts.map(fact => ({ id: fact.id, revision: fact.revision, chosen: fact.wording })), narrative);
}

type ExpectedFact = { id: string; revision: string; chosen: string; kind?: string; source?: string; contribution?: string };

function validProjection(value: unknown, language: WritingLanguage, role: string, facts: ExpectedFact[],
  narrative: MaterialRequest['narrative']): value is LocalLetterProjection {
  if (!exact(value, ['letter','direction']) || !validDirection(value.direction, language) ||
    !exact(value.letter, ['version','language','style','applicability','role','passages'])) return false;
  const { letter, direction } = value;
  if (!writerVersion(letter.version) || letter.language !== language || letter.role !== role ||
    letter.applicability !== direction.state || letter.style !== (direction.state === 'applied' ? 'short_sentences' : 'regular') ||
    !Array.isArray(letter.passages) || letter.passages.length !== 2) return false;
  const [application, evidence] = letter.passages;
  const finished = letter.version === 'v2';
  if (!exact(application, ['slot','segments']) || application.slot !== 'application' ||
    !Array.isArray(application.segments) || application.segments.length !== (finished ? 2 : 1) ||
    !generated(application.segments[0]) || (finished && !generated(application.segments[1])) ||
    !exact(evidence, ['slot','segments']) || evidence.slot !== 'evidence' || !Array.isArray(evidence.segments) ||
    evidence.segments.length !== (facts.length + (narrative ? 1 : 0)) * 2 + (finished ? 1 : 0)) return false;
  let lines = role.split('\n').length + application.segments.reduce((count, segment) => count + segment.text.split('\n').length, 0);
  for (let i=0;i<facts.length;i++) {
    const intro = evidence.segments[i*2], segment = evidence.segments[i*2+1], fact = facts[i];
    if (!generated(intro) || !exact(segment, ['kind','id','revision','factKind','source','text']) ||
      segment.kind !== 'fact' || segment.id !== fact.id || segment.revision !== fact.revision ||
      (fact.kind === undefined ? segment.factKind !== 'employment' && segment.factKind !== 'project'
        : segment.factKind !== fact.kind || segment.source !== fact.source || segment.text !== fact.contribution) ||
      typeof segment.source !== 'string' || segment.text !== fact.chosen) return false;
    lines += intro.text.split('\n').length + fact.chosen.split('\n').length;
  }
  if (narrative) {
    const intro = evidence.segments[facts.length*2], segment = evidence.segments[facts.length*2+1];
    if (!generated(intro) || !exact(segment, ['kind','fileVersionId','contentDigest','text']) ||
      segment.kind !== 'narrative' || segment.fileVersionId !== narrative.fileVersionId ||
      segment.contentDigest !== narrative.contentDigest || segment.text !== narrative.excerpt) return false;
    lines += intro.text.split('\n').length + narrative.excerpt.split('\n').length;
  }
  if (finished) {
    const closing = evidence.segments.at(-1);
    if (!generated(closing)) return false;
    lines += closing.text.split('\n').length;
  }
  return lines <= 64;
}
export function localDirectionExplanation(direction: PublicDirection): string {
  switch (direction.state) {
    case 'verified_empty': return 'No saved writing direction. The regular local style will be used.';
    case 'withdrawn': return 'Your writing direction was withdrawn. The regular local style will be used.';
    case 'language_excluded': return 'Your saved direction covers a different document language. The regular local style will be used.';
    case 'unsupported_direction': return 'Your confirmed direction is not supported by this local writer. It stays saved and is not applied. The regular local style will be used.';
    case 'applied': return 'Your confirmed short-sentences direction applies to this language.';
  }
}
type BodyPart = { segment: Segment; label?: string } | { slot: LetterSlot; text: string };

// Rust str::trim uses the Unicode White_Space property, which differs from
// JavaScript's String.trim for characters such as U+0085 and U+FEFF.
const supplied = (text: string | undefined): text is string => text !== undefined && /[^\p{White_Space}]/u.test(text);

function finishedLocalBody(letter: LocalLetter, wording?: LetterWording): BodyPart[] {
  const [application, evidence] = letter.passages;
  function override(slot: 'opening' | 'closing', original: Segment): BodyPart {
    const personal = wording?.[slot];
    return supplied(personal) ? { slot, text: personal } : { segment: original, label: 'Local composition · ' + letterSlots[slot] };
  }
  const body: BodyPart[] = [override('opening', application.segments[0]),
    { segment: application.segments[1], label: 'Local composition · Application' }];
  const motivation = wording?.motivation;
  if (supplied(motivation)) body.push({ slot: 'motivation', text: motivation });
  for (const segment of evidence.segments.slice(0, -1)) body.push({ segment });
  body.push(override('closing', evidence.segments[evidence.segments.length - 1]));
  return body;
}

export function validFinishedFileParagraphs(projection: LocalLetterProjection, wording: LetterWording) {
  return 1 + finishedLocalBody(projection.letter, wording).reduce((count, part) =>
    count + ('slot' in part ? part.text : part.segment.text).split('\n').length, 0) <= 64;
}

/** The words of a letter's body, one entry for each of its parts. */
export function localLetterTexts(projection: LocalLetterProjection, wording?: LetterWording): string[] {
  if (projection.letter.version === 'v1') return [...projection.letter.passages.flatMap(passage => passage.segments.map(segment => segment.text)),
    ...Object.values(wording ?? {})];
  return finishedLocalBody(projection.letter, wording).map(part => 'slot' in part ? part.text : part.segment.text);
}

export function appendLocalLetterBody(area: HTMLElement, projection: LocalLetterProjection, wording?: LetterWording) {
  const doc = area.ownerDocument;
  const note = doc.createElement('p');
  note.textContent = 'Local letter · ' + localDirectionExplanation(projection.direction);
  area.append(note);
  function appendSegment(segment: Segment, label = 'Local composition') {
    const paragraph = doc.createElement('p'); paragraph.className = 'local-letter-passage'; paragraph.textContent = segment.text;
    const source = doc.createElement('small');
    source.textContent = segment.kind === 'generated' ? label :
      segment.kind === 'fact' ? 'Confirmed fact · ' + segment.source + ' · Fact ' + segment.id + ' · Revision ' + segment.revision :
      'Selected narrative · Version ' + segment.fileVersionId + ' · SHA-256 ' + segment.contentDigest;
    area.append(paragraph, source);
  }
  if (projection.letter.version === 'v1') {
    for (const passage of projection.letter.passages) for (const segment of passage.segments) appendSegment(segment);
    return;
  }
  for (const part of finishedLocalBody(projection.letter, wording)) {
    if ('slot' in part) {
      const label = doc.createElement('h4'); label.textContent = letterSlots[part.slot] + ' · You';
      const paragraph = doc.createElement('p'); paragraph.className = 'profile-text'; paragraph.textContent = part.text;
      area.append(label, paragraph);
    } else appendSegment(part.segment, part.label);
  }
}

/** Read the exact reference with the protected writing visit, never by label. */
export function localDirectionSource(doc: Document, adapter: WritingPreferenceAdapter, direction: PublicDirection,
  current: () => boolean, onChanged?: () => void) {
  const panel = doc.createElement('div'), status = doc.createElement('p'), content = doc.createElement('div');
  const button = doc.createElement('button'); button.type = 'button'; button.className = 'button button-secondary';
  button.textContent = 'View original direction'; status.setAttribute('role','status');
  panel.append(button,status,content);
  let live = true, controller: AbortController | null = null, visit: string | null = null;
  let busy = false;
  const owned = (attempt: AbortController) => live && panel.isConnected && current() && controller === attempt && !attempt.signal.aborted;
  function retire() {
    controller?.abort(); controller = null;
    if (visit) { const retiring = visit; visit = null; try { adapter.retire(retiring); } catch { /* The local visit is still retired. */ } }
  }
  button.hidden = direction.state === 'verified_empty';
  button.onclick = async () => {
    if (!live || !current() || busy || direction.state === 'verified_empty') return;
    retire(); busy = true; button.setAttribute('aria-disabled','true'); content.replaceChildren();
    status.textContent = 'Checking the original writing direction…';
    const attempt = new AbortController(); controller = attempt;
    try {
      const opened = await adapter.open(attempt.signal);
      if (!owned(attempt)) { if (opened.kind === 'available') adapter.retire(opened.visit); return; }
      if (opened.kind !== 'available') throw new Error('unavailable');
      visit = opened.visit;
      if (onChanged && (opened.snapshot.pending || opened.snapshot.current?.id !== direction.sourceReference)) {
        onChanged(); return;
      }
      const result = await adapter.source(visit,direction.sourceReference);
      if (!owned(attempt)) return;
      if (result.kind !== 'available' || result.visit !== visit || result.revision.id !== direction.sourceReference ||
        result.revision.state !== (direction.state === 'withdrawn' ? 'withdrawn' : 'current') ||
        ('languages' in direction && JSON.stringify(result.revision.languages)!==JSON.stringify(direction.languages))) throw new Error('unavailable');
      if (onChanged) {
        const latest = await adapter.current(visit);
        if (!owned(attempt)) return;
        if (latest.kind !== 'available' || latest.visit !== visit || latest.snapshot.pending ||
          latest.snapshot.current?.id !== direction.sourceReference || latest.snapshot.current.text !== result.revision.text) {
          onChanged(); return;
        }
      }
      const words = doc.createElement('p'); words.className = 'local-letter-passage'; words.textContent = result.revision.text;
      const label = doc.createElement('p'); label.textContent = 'Original writing direction · ' + result.revision.confirmedAt;
      content.append(label,words); status.textContent = 'Original direction checked.';
    } catch { if (owned(attempt)) status.textContent = 'The original direction could not be verified. Check again.'; }
    finally {
      if (controller === attempt) { retire(); busy = false; button.removeAttribute('aria-disabled'); }
    }
  };
  return { panel, dispose() { live = false; retire(); content.replaceChildren(); status.textContent=''; panel.remove(); } };
}
