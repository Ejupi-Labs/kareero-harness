import './campaign-letter-direction.css';
import type { MaterialReview, MaterialRequest } from './campaign-reviewed-material';
import type { WritingLanguage, WritingPreferenceAdapter } from './writing-preference-view-contract';
import { writingRevisionIdentity } from './writing-preference-command-reply';

export type LocalLetterIntent = { version: 'v1'; expected: string };
export type PublicDirection =
  | { state: 'verified_empty' }
  | { state: 'withdrawn'; sourceReference: string }
  | { state: 'language_excluded' | 'unsupported_direction' | 'applied'; sourceReference: string; languages: WritingLanguage[] };
export type LocalLetterExpected = { intent: LocalLetterIntent; direction: PublicDirection };
type Segment =
  | { kind: 'generated'; text: string }
  | { kind: 'fact'; id: string; revision: string; factKind: 'employment' | 'project'; source: string; text: string }
  | { kind: 'narrative'; fileVersionId: string; contentDigest: string; text: string };
export type LocalLetter = {
  version: 'v1'; language: WritingLanguage; style: 'regular' | 'short_sentences';
  applicability: PublicDirection['state']; role: string;
  passages: [{ slot: 'application'; segments: Segment[] }, { slot: 'evidence'; segments: Segment[] }];
};
export type LocalLetterProjection = { letter: LocalLetter; direction: PublicDirection };

const exact = (value: unknown, keys: string[]): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value) &&
    Reflect.ownKeys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
const hash = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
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
    value.intent.version === 'v1' && hash(value.intent.expected) && validDirection(value.direction, request.language);
}
const generated = (segment: unknown): segment is Segment & { kind: 'generated' } =>
  exact(segment, ['kind','text']) && segment.kind === 'generated' && typeof segment.text === 'string' &&
    segment.text.trim().length > 0 && [...segment.text].length <= 4000 &&
    !/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\uD800-\uDFFF]/u.test(segment.text);
export function validLocalLetterProjection(value: unknown, review: MaterialReview): value is LocalLetterProjection {
  const { request, source, facts } = review.draft;
  if (request.kind !== 'letter' || !request.campaignId || request.pantaContextId !== undefined ||
    !request.operationId || !facts.length || !localLetterLanguage(request.language) ||
    !exact(value, ['letter','direction']) || !validDirection(value.direction, request.language) ||
    !exact(value.letter, ['version','language','style','applicability','role','passages'])) return false;
  const { letter, direction } = value;
  if (letter.version !== 'v1' || letter.language !== request.language || letter.role !== source.listingTitle ||
    letter.applicability !== direction.state || letter.style !== (direction.state === 'applied' ? 'short_sentences' : 'regular') ||
    !Array.isArray(letter.passages) || letter.passages.length !== 2) return false;
  const [application, evidence] = letter.passages;
  if (!exact(application, ['slot','segments']) || application.slot !== 'application' ||
    !Array.isArray(application.segments) || application.segments.length !== 1 || !generated(application.segments[0]) ||
    !exact(evidence, ['slot','segments']) || evidence.slot !== 'evidence' || !Array.isArray(evidence.segments) ||
    evidence.segments.length !== (facts.length + (request.narrative ? 1 : 0)) * 2) return false;
  let lines = source.listingTitle.split('\n').length + application.segments[0].text.split('\n').length;
  for (let i=0;i<facts.length;i++) {
    const intro = evidence.segments[i*2], segment = evidence.segments[i*2+1], fact = facts[i];
    if (!generated(intro) || !exact(segment, ['kind','id','revision','factKind','source','text']) ||
      segment.kind !== 'fact' || segment.id !== fact.id || segment.revision !== fact.revision || segment.factKind !== fact.kind ||
      segment.source !== fact.source || segment.text !== fact.contribution || segment.text !== request.facts[i].wording) return false;
    lines += intro.text.split('\n').length + fact.contribution.split('\n').length;
  }
  if (request.narrative) {
    const intro = evidence.segments[facts.length*2], segment = evidence.segments[facts.length*2+1], narrative = request.narrative;
    if (!generated(intro) || !exact(segment, ['kind','fileVersionId','contentDigest','text']) ||
      segment.kind !== 'narrative' || segment.fileVersionId !== narrative.fileVersionId ||
      segment.contentDigest !== narrative.contentDigest || segment.text !== narrative.excerpt) return false;
    lines += intro.text.split('\n').length + narrative.excerpt.split('\n').length;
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
export function appendLocalLetterBody(area: HTMLElement, projection: LocalLetterProjection) {
  const doc = area.ownerDocument;
  const note = doc.createElement('p');
  note.textContent = 'Local letter · ' + localDirectionExplanation(projection.direction);
  area.append(note);
  for (const passage of projection.letter.passages) for (const segment of passage.segments) {
    const paragraph = doc.createElement('p'); paragraph.className = 'local-letter-passage'; paragraph.textContent = segment.text;
    const source = doc.createElement('small');
    source.textContent = segment.kind === 'generated' ? 'Local composition' :
      segment.kind === 'fact' ? 'Confirmed fact · ' + segment.source + ' · Fact ' + segment.id + ' · Revision ' + segment.revision :
      'Selected narrative · Version ' + segment.fileVersionId + ' · SHA-256 ' + segment.contentDigest;
    area.append(paragraph, source);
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
