// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApplicationPacket } from './application-packet';
import { browserAssessmentId, type BrowserListing } from './browser-listings';
import type { PostingChoice } from './local-assessments';
import { packetAdapter, type Operation, type PacketContext, type PacketDraft, type Reviewed, type Saved } from './local-packets';
import type { Fact } from './local-profile-facts';

const uuid = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const capturedAt = '2026-12-01T10:20:30.000Z';
const capture: BrowserListing = {
  commitReceiptId: uuid(2), operationId: uuid(3), payloadSha256: 'c'.repeat(64),
  payload: {
    schemaVersion: 1, title: 'Water quality assistant', employer: 'Juniper River Laboratory',
    excerpt: 'Collect samples and maintain the laboratory index.', observedAt: capturedAt,
    source: {
      kind: 'odoo-recruitment', origin: 'https://example.test', listingId: 'listing-42',
      originalUrl: 'https://example.test/jobs/water-quality',
    },
  },
};
const scope = { goalId: uuid(1), vacancyId: browserAssessmentId(capture) };
const current: PostingChoice = {
  selection: { ...scope, postingIndex: null, revision: 'a'.repeat(64) },
  source: {
    ...scope, goalTitle: 'River research', provider: 'Browser', listingTitle: capture.payload.title,
    listingId: capture.payload.source.listingId, observedAt: capturedAt, postingIndex: null,
    source: null, advertisedType: null, lastCheckedAt: null, referenceState: 'attached', browserObservation: capture,
  },
};
const mapped: Fact = {
  id: uuid(4), revision: uuid(5), kind: 'project', contribution: 'Mapped a stream network.',
  source: 'Confirmed field notebook', confirmedAt: capturedAt,
};
const indexed: Fact = {
  id: uuid(6), revision: uuid(7), kind: 'employment', contribution: 'Indexed sample records.',
  source: 'Confirmed laboratory journal', confirmedAt: capturedAt,
};
const operation = (version: number): Operation => ({
  ...scope, operationId: uuid(20 + version), digest: String(version).repeat(64),
});

function review(draft: PacketDraft, posting: PostingChoice, facts: Fact[]): Reviewed {
  return {
    draft, source: posting.source, reviewedAt: capturedAt,
    facts: draft.facts.map((wording) => facts.find((fact) => fact.id === wording.id && fact.revision === wording.revision)!),
    documents: {
      cv: draft.facts.map((wording) => ({ style: 'body' as const, text: wording.cv })),
      letter: [{ style: 'body', text: draft.narrative }, ...draft.facts.map((wording) => ({ style: 'body' as const, text: wording.letter }))],
    },
  };
}
function version(n: number, posting = current, facts = [mapped, indexed]): Saved {
  const draft: PacketDraft = {
    selection: posting.selection, baseVersion: n - 1, name: '', contact: '', narrativeApproved: true,
    narrative: `Motivation reviewed for version ${n}.`,
    facts: facts.map((fact) => ({ id: fact.id, revision: fact.revision, cv: `${fact.contribution} CV wording ${n}.`,
      letter: `${fact.contribution} Letter wording ${n}.`, wordingApproved: true })),
  };
  return { operation: operation(n), savedAt: `2026-12-0${n + 1}T10:20:30.000Z`, version: n, reviewed: review(draft, posting, facts) };
}
const row = (saved: Saved) => ({ version: saved.version, savedAt: saved.savedAt, operationId: saved.operation.operationId });
const earlier = version(1), latest = version(2), next = version(3);
const history: PacketContext = { postings: [current], facts: [mapped, indexed], history: [row(latest), row(earlier)] };
const marker = 'application-packet-pending.' + scope.goalId + '.' + scope.vacancyId;
const wait = () => new Promise((resolve) => setTimeout(resolve, 0));
const deferred = () => {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>((done) => { resolve = done; });
  return { promise, resolve };
};

afterEach(() => {
  document.getSelection()?.removeAllRanges();
  localStorage.clear();
  document.body.replaceChildren();
});

function fixture() {
  let context: () => unknown = () => structuredClone(history);
  let read: (id: string) => unknown = (id) => structuredClone([earlier, latest].find((item) => item.operation.operationId === id) ?? null);
  let check: (op: Operation) => unknown = () => null;
  let save: (op: Operation) => unknown = () => structuredClone(next);
  let preview: (draft: PacketDraft) => unknown = (draft) => ({
    reviewed: review(draft, current, history.facts), operation: operation(draft.baseVersion + 1), questions: [],
  });
  const calls = vi.fn(async (command: string, args: Record<string, unknown>) => {
    const input = args.input as Operation;
    switch (command) {
      case 'get_packet_context': return context();
      case 'get_application_packet': return read(input.operationId);
      case 'check_application_packet_save': return check(input);
      case 'save_application_packet': return save(input);
      case 'preview_application_packet': return preview(args.input as PacketDraft);
      case 'export_application_packet': return { cv: 'local/Frozen CV.docx', letter: 'local/Frozen letter.docx' };
      default: throw new Error('Unexpected request: ' + command);
    }
  });
  const host = document.createElement('main');
  document.body.append(host);
  const used = vi.fn<(item: Saved) => void>();
  const back = vi.fn();
  let visit: ReturnType<typeof mountApplicationPacket>;
  const mount = (origin?: 'direct' | 'agent') => {
    const entry = origin === 'agent' ? { origin: 'agent' as const, vacancy: {
      id: scope.vacancyId, provider: 'Browser' as const, title: capture.payload.title,
      employer: capture.payload.employer, observedAt: capturedAt,
    }, packet: null } : { origin: 'goal' as const, listing: capture };
    visit = mountApplicationPacket(host, scope, () => { back(); visit.dispose(); },
      packetAdapter(calls), origin === 'direct' ? undefined : used, entry);
    return visit;
  };
  const button = (label: string | RegExp) => [...host.querySelectorAll('button')].find((b) =>
    typeof label === 'string' ? b.textContent === label : label.test(b.textContent ?? ''));
  const click = async (label: string | RegExp) => {
    const target = button(label);
    expect(target, String(label)).toBeDefined();
    expect(target!.disabled, String(label)).toBe(false);
    target!.click(); await wait();
  };
  // The exact new primary label is asserted separately. Opening the existing row also
  // lets the rejection cases exercise native replies before the presentation changes.
  const openVersion = (n: number) => click(new RegExp(`^Open (?:saved )?version ${n}(?:\\s|$)`));
  const fields = (label: string) => [...host.querySelectorAll('label')].filter((l) => l.textContent === label)
    .map((label) => {
      const control = label.control;
      expect(control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement).toBe(true);
      return control as HTMLInputElement | HTMLTextAreaElement;
    });
  const inputs = (command: string) => calls.mock.calls.filter(([name]) => name === command).map(([, args]) => args.input);
  return {
    calls, host, used, back, mount, button, click, openVersion, fields, inputs,
    context: (answer: typeof context) => { context = answer; }, read: (answer: typeof read) => { read = answer; },
    check: (answer: typeof check) => { check = answer; }, save: (answer: typeof save) => { save = answer; },
    preview: (answer: typeof preview) => { preview = answer; },
    unavailableUse: () => !button('Use this version in agent session') || button('Use this version in agent session')!.disabled,
  };
}

describe('Bound Browser packet context', () => {
  it('accepts a single attached posting, exact selection and descending distinct history', async () => {
    const invoke = vi.fn(async () => structuredClone(history));
    await expect(packetAdapter(invoke).context(scope)).resolves.toEqual(history);
    expect(invoke).toHaveBeenCalledExactlyOnceWith('get_packet_context', { input: scope });
  });

  it.each<[string, (value: PacketContext) => void]>([
    ['two postings for the one capture', (v) => { v.postings.push(structuredClone(v.postings[0])); }],
    ['another receipt with the same listing', (v) => { v.postings[0].source.browserObservation!.commitReceiptId = uuid(99); }],
    ['another observation time', (v) => { v.postings[0].source.observedAt = earlier.savedAt; }],
    ['a conflicting selection', (v) => { v.postings[0].selection.postingIndex = 0; }],
    ['official evidence beside the Browser observation', (v) => {
      Object.assign(v.postings[0].source, { officialSource: { listingId: capture.payload.source.listingId } });
    }],
    ['the same version under two operations', (v) => { v.history[1].version = v.history[0].version; }],
    ['the same operation under two versions', (v) => { v.history[1].operationId = v.history[0].operationId; }],
    ['oldest history first', (v) => { v.history.reverse(); }],
  ])('refuses %s in the packet context', async (_label, damage) => {
    const value = structuredClone(history); damage(value);
    await expect(packetAdapter(async () => value).context(scope)).rejects.toThrow();
  });
});

describe('Reopening the captured application', () => {
  it('recognizes the capture and newest saved version before acting, with the older document and fresh start available', async () => {
    const f = fixture(); f.mount(); await wait();
    for (const text of [current.source.goalTitle, capture.payload.title, capture.payload.employer!, capturedAt,
      capture.commitReceiptId, capture.payload.source.originalUrl, capture.payload.excerpt!, latest.savedAt]) {
      expect(f.host.textContent).toContain(text);
    }
    expect([...f.host.querySelectorAll('a')].some((a) => a.href === capture.payload.source.originalUrl)).toBe(false);
    expect(f.button(/^Open saved version 2(?:\s|$)/)).toBeDefined();
    expect(f.button('Start a new version')).toBeDefined();
    expect(f.fields('Why are you applying?')).toHaveLength(0);
    expect(f.calls.mock.calls).toEqual([['get_packet_context', { input: scope }]]);

    await f.openVersion(2);
    expect(f.host.textContent).toContain(latest.reviewed.documents.cv[0].text);
    expect(f.host.textContent).toContain(latest.reviewed.documents.letter[0].text);
    expect(f.host.textContent).toContain(mapped.source);
    expect(f.used).not.toHaveBeenCalled();
    await f.click('Use this version in agent session');
    expect(f.used).toHaveBeenCalledExactlyOnceWith(latest);

    await f.openVersion(1);
    expect(f.host.textContent).toContain(earlier.reviewed.documents.letter[0].text);
    expect(f.unavailableUse()).toBe(true);
    expect(f.inputs('get_application_packet')).toEqual([
      { ...scope, operationId: latest.operation.operationId }, { ...scope, operationId: earlier.operation.operationId },
    ]);
    expect(f.inputs('export_application_packet')).toEqual([]);
    await f.click('Export Word documents');
    expect(f.inputs('export_application_packet')).toEqual([{ ...scope, operationId: earlier.operation.operationId }]);
    expect(f.inputs('save_application_packet')).toEqual([]);
  });

  it('starts fresh only on request, leaving a saved row intact and using the latest base', async () => {
    const f = fixture();
    f.preview((draft) => ({ reviewed: review(draft, current, history.facts), operation: null, questions: ['Choose motivation and facts.'] }));
    f.mount(); await wait(); await f.click('Start a new version');
    expect(f.fields('Why are you applying?')[0].value).toBe('');
    expect(f.fields('Include ' + mapped.contribution)[0]).toHaveProperty('checked', false);
    await f.click('Review CV and cover letter');
    expect(f.inputs('preview_application_packet')).toEqual([{
      selection: current.selection, baseVersion: latest.version, name: '', contact: '', narrative: '', narrativeApproved: false, facts: [],
    }]);
    expect(f.host.textContent).toContain('Choose motivation and facts.');
    expect(f.inputs('get_application_packet')).toEqual([]);
    expect(f.inputs('save_application_packet')).toEqual([]);
    expect(f.button(/^Open (?:saved )?version 2(?:\s|$)/)).toBeDefined();
  });

  it.each<[string, (v: Saved) => unknown]>([
    ['missing receipt', () => null],
    ['unavailable receipt', () => { throw new Error('store unavailable'); }],
    ['another operation', (v) => ({ ...v, operation: earlier.operation })],
    ['another version at the same operation', (v) => { v.version = 3; v.reviewed.draft.baseVersion = 2; return v; }],
    ['another saved date', (v) => ({ ...v, savedAt: earlier.savedAt })],
    ['another attachment receipt', (v) => { v.reviewed.source.browserObservation!.commitReceiptId = uuid(99); return v; }],
    ['different capture wording under the same tuple', (v) => { v.reviewed.source.browserObservation!.payload.excerpt = 'Changed observation.'; return v; }],
    ['an unrelated selection revision', (v) => { v.reviewed.draft.selection.revision = 'b'.repeat(64); return v; }],
    ['a changed goal title under the same revision', (v) => { v.reviewed.source.goalTitle = 'Other goal title'; return v; }],
    ['a goal rename and a changed capture', (v) => {
      v.reviewed.source.goalTitle = 'Other goal title'; v.reviewed.draft.selection.revision = 'b'.repeat(64);
      v.reviewed.source.browserObservation!.payload.employer = 'Other employer'; return v;
    }],
    ['a different reviewed fact reference', (v) => { v.reviewed.facts[0].revision = uuid(99); return v; }],
  ])('keeps the previous saved view when a lookup returns %s', async (_label, damage) => {
    const f = fixture(); f.mount(); await wait(); await f.openVersion(1);
    const prior = earlier.reviewed.documents.letter[0].text;
    expect(f.host.textContent).toContain(prior);
    f.read(() => damage(structuredClone(latest)));
    await f.openVersion(2);
    expect(f.host.textContent).toContain(prior);
    expect(f.host.textContent).not.toContain(latest.reviewed.documents.letter[0].text);
    expect(f.host.querySelector('[role=status]')?.textContent?.trim()).toBeTruthy();
    expect(f.inputs('get_application_packet')).toEqual([
      { ...scope, operationId: earlier.operation.operationId }, { ...scope, operationId: latest.operation.operationId },
    ]);
    expect(f.inputs('save_application_packet')).toEqual([]);
    expect(f.used).not.toHaveBeenCalled();
    expect(f.inputs('export_application_packet')).toEqual([]);
  });

  it('reads the frozen earlier goal title and fact revision, then reviews a deliberate revision against current facts', async () => {
    const f = fixture();
    const oldPosting: PostingChoice = { selection: { ...current.selection, revision: 'b'.repeat(64) },
      source: { ...current.source, goalTitle: 'Previous river goal' } };
    const old = version(1, oldPosting);
    const changedFact = { ...indexed, revision: uuid(8), contribution: 'Indexed and verified sample records.' };
    const nowFacts = [mapped, changedFact];
    f.context(() => ({ ...structuredClone(history), facts: nowFacts }));
    f.read((id) => id === old.operation.operationId ? structuredClone(old) : structuredClone(latest));
    let reviewed!: Reviewed;
    f.preview((draft) => {
      reviewed = review(draft, current, nowFacts);
      return { reviewed, operation: next.operation, questions: [] };
    });
    f.save((op) => ({ ...next, operation: op, reviewed }));
    f.mount(); await wait(); await f.openVersion(1);
    expect(f.host.textContent).toContain(oldPosting.source.goalTitle);
    expect(f.host.textContent).toContain(old.reviewed.documents.letter[0].text);
    expect(f.host.textContent).toContain(indexed.contribution);
    expect(f.host.textContent).toMatch(/noncurrent|previous goal|earlier goal|evidence.{0,30}(?:changed|historical|older)/i);
    expect(f.unavailableUse()).toBe(true);
    await f.click('Revise this version');
    expect(f.fields('Why are you applying?')[0].value).toBe(old.reviewed.draft.narrative);
    expect(f.fields('Include ' + mapped.contribution)[0]).toHaveProperty('checked', true);
    expect(f.fields('CV wording')[0].value).toBe(old.reviewed.draft.facts[0].cv);
    expect(f.fields('Include ' + changedFact.contribution)[0]).toHaveProperty('checked', false);
    expect(f.fields('I confirm my revised wording matches this fact')[0]).toHaveProperty('checked', true);
    f.fields('Include ' + changedFact.contribution)[0].click();
    expect(f.fields('I confirm my revised wording matches this fact')[1]).toHaveProperty('checked', false);
    f.fields('I confirm my revised wording matches this fact')[1].click();
    await f.click('Review CV and cover letter');
    const draft = f.inputs('preview_application_packet')[0] as PacketDraft;
    expect(draft.selection).toEqual(current.selection);
    expect(draft.baseVersion).toBe(latest.version);
    expect(draft.facts).toEqual([old.reviewed.draft.facts[0], {
      id: changedFact.id, revision: changedFact.revision, cv: changedFact.contribution, letter: changedFact.contribution, wordingApproved: true,
    }]);
    expect(f.inputs('save_application_packet')).toEqual([]);
    await f.click('Save reviewed version');
    expect(f.inputs('save_application_packet')).toEqual([next.operation]);
    expect(f.host.textContent).toContain('Version 3');
    await f.openVersion(1);
    expect(f.host.textContent).toContain(old.reviewed.documents.cv[1].text);
    expect(f.host.textContent).toContain(old.reviewed.documents.letter[0].text);
    expect(f.used).not.toHaveBeenCalled();
    expect(f.inputs('export_application_packet')).toEqual([]);
  });
});

describe('The remembered packet save', () => {
  it('keeps the remembered operation and checks it directly before an unavailable current context', async () => {
    localStorage.setItem(marker, JSON.stringify(next.operation));
    const f = fixture();
    f.context(() => { throw new Error('context unavailable'); });
    f.mount(); await wait();
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    expect(f.host.querySelector('[role=status]')?.textContent?.trim()).toBeTruthy();
    expect(f.inputs('get_packet_context')).toEqual([]);
    expect(f.inputs('check_application_packet_save')).toEqual([]);
    expect(f.inputs('save_application_packet')).toEqual([]);
    expect(f.button('Check this save')).toBeDefined();
    expect(f.button('Retry the same save')).toBeUndefined();
    expect(f.fields('Why are you applying?')).toHaveLength(0);
    f.check(() => structuredClone(next));
    await f.click('Check this save');
    expect(f.inputs('check_application_packet_save')).toEqual([next.operation]);
    expect(localStorage.getItem(marker)).toBeNull();
    expect(document.activeElement?.textContent).toBe('Application packet');
    expect(f.host.textContent).toContain(next.reviewed.documents.cv[0].text);
    expect(f.inputs('get_packet_context')).toEqual([]);
    await f.click('Revise this version');
    expect(f.inputs('get_packet_context')).toEqual([scope]);
    expect(f.host.textContent).toContain(next.reviewed.documents.cv[0].text);
    expect(f.inputs('save_application_packet')).toEqual([]);
  });

  it.each<[string, (value: PacketContext) => void]>([
    ['missing the recovered row', value => { value.history.shift(); }],
    ['changing its saved time', value => { value.history[0].savedAt = latest.savedAt; }],
    ['changing its operation', value => { value.history[0].operationId = uuid(99); }],
    ['changing its version', value => { value.history[0].version = 4; }],
    ['changing a fact under the same confirmed revision', value => { value.facts[0].contribution = 'Substituted confirmed wording.'; }],
  ])('keeps the cold recovered copy when a deliberate revision reads history %s', async (_label, damage) => {
    localStorage.setItem(marker, JSON.stringify(next.operation));
    const f = fixture(); f.check(() => structuredClone(next));
    f.mount(); await wait(); await f.click('Check this save');
    expect(localStorage.getItem(marker)).toBeNull();
    expect(f.inputs('get_packet_context')).toEqual([]);
    const returned = structuredClone({ ...history, history: [row(next), ...history.history] });
    damage(returned);
    f.context(() => returned);
    await f.click('Revise this version');
    expect(f.inputs('get_packet_context')).toEqual([scope]);
    expect(f.host.textContent).toContain(next.reviewed.documents.cv[0].text);
    expect(f.host.textContent).toContain(next.reviewed.documents.letter[0].text);
    expect(f.host.textContent).not.toContain('Substituted confirmed wording.');
    expect(f.fields('Why are you applying?')).toHaveLength(0);
    expect(f.button('Export Word documents')).toBeDefined();
    expect(f.used).not.toHaveBeenCalled();
    expect(f.inputs('preview_application_packet')).toEqual([]);
    expect(f.inputs('save_application_packet')).toEqual([]);
  });

  it('revises the cold recovered historical version against a consistent newer history without inheriting the newer wording', async () => {
    const subsequent = version(4);
    localStorage.setItem(marker, JSON.stringify(next.operation));
    const f = fixture(); f.check(() => structuredClone(next));
    f.mount(); await wait(); await f.click('Check this save');
    f.context(() => structuredClone({ ...history, history: [row(subsequent), row(next), ...history.history] }));
    await f.click('Revise this version');
    expect(f.inputs('get_packet_context')).toEqual([scope]);
    expect(f.fields('Why are you applying?')[0].value).toBe(next.reviewed.draft.narrative);
    expect(f.fields('I approve this motivation for the letter')[0]).toHaveProperty('checked', true);
    for (const [index, pick] of next.reviewed.draft.facts.entries()) {
      expect(f.fields('CV wording')[index].value).toBe(pick.cv);
      expect(f.fields('Cover letter wording')[index].value).toBe(pick.letter);
      expect(f.fields('I confirm my revised wording matches this fact')[index]).toHaveProperty('checked', true);
    }
    expect(f.inputs('preview_application_packet')).toEqual([]);
    expect(f.inputs('get_application_packet')).toEqual([]);
    await f.click('Review CV and cover letter');
    expect(f.inputs('preview_application_packet')).toEqual([{ ...next.reviewed.draft, baseVersion: subsequent.version }]);
    expect(f.inputs('save_application_packet')).toEqual([]);
    expect(f.used).not.toHaveBeenCalled();
  });

  it.each<[string, () => unknown]>([
    ['an unavailable Check', () => { throw new Error('unavailable'); }],
    ['an unresolved packet conflict', () => { throw { code: 'packet_conflict' }; }],
    ['the wrong review digest', () => ({ ...next, operation: { ...next.operation, digest: 'c'.repeat(64) } })],
    ['a version inconsistent with its reviewed base', () => ({ ...next, version: 2 })],
    ['a different capture under the right operation', () => {
      const wrong = structuredClone(next); wrong.reviewed.source.browserObservation!.payload.excerpt = 'Changed observation.'; return wrong;
    }],
  ])('holds the exact original marker after %s', async (_label, answer) => {
    localStorage.setItem(marker, JSON.stringify(next.operation));
    const f = fixture(); f.check(answer); f.mount(); await wait();
    expect(f.inputs('get_packet_context')).toEqual([]);
    expect(f.inputs('check_application_packet_save')).toEqual([]);
    await f.click('Check this save');
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    expect(f.button('Check this save')).toBeDefined();
    expect(f.button('Retry the same save')).toBeUndefined();
    expect(f.host.textContent).not.toContain(next.reviewed.documents.letter[0].text);
    expect(f.inputs('check_application_packet_save')).toEqual([next.operation]);
    expect(f.inputs('save_application_packet')).toEqual([]);
    f.check(() => structuredClone(next));
    await f.click('Check this save');
    expect(f.inputs('check_application_packet_save')).toEqual([next.operation, next.operation]);
    expect(localStorage.getItem(marker)).toBeNull();
    expect(f.host.textContent).toContain(next.reviewed.documents.letter[0].text);
  });

  it('offers Retry only after an exact absent Check and keeps the original operation without a current context', async () => {
    localStorage.setItem(marker, JSON.stringify(next.operation));
    const f = fixture(); const originalVisit = f.mount(); await wait();
    expect(f.button('Check this save')).toBeDefined();
    expect(f.button('Retry the same save')).toBeUndefined();
    expect(f.inputs('get_packet_context')).toEqual([]);
    expect(f.inputs('save_application_packet')).toEqual([]);
    await f.click('Check this save');
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    expect(f.inputs('check_application_packet_save')).toEqual([next.operation]);
    await f.click('Retry the same save');
    expect(document.activeElement?.textContent).toBe('Application packet');
    expect(f.inputs('save_application_packet')).toEqual([next.operation]);
    expect(f.host.textContent).toContain(next.reviewed.documents.letter[0].text);
    expect(localStorage.getItem(marker)).toBeNull();
    expect(f.used).not.toHaveBeenCalled();
    expect(f.inputs('export_application_packet')).toEqual([]);
    expect(f.inputs('get_packet_context')).toEqual([]);
    // The recovered copy deliberately has no history until a new explicit visit.
    originalVisit.dispose();
    f.context(() => structuredClone({ ...history, history: [row(next), ...history.history] }));
    f.mount(); await wait();
    await f.openVersion(2);
    expect(document.activeElement?.textContent).toBe('Application packet');
    expect(f.host.textContent).toContain(latest.reviewed.documents.letter[0].text);
  });

  it('cannot reconstruct a receipt from an unrequested history row when the exact Check reports absence', async () => {
    localStorage.setItem(marker, JSON.stringify(next.operation));
    const f = fixture();
    f.context(() => structuredClone({ ...history, history: [row(next), ...history.history] }));
    f.mount(); await wait(); await f.click('Check this save');
    expect(f.inputs('get_packet_context')).toEqual([]);
    expect(f.inputs('get_application_packet')).toEqual([]);
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    expect(f.host.textContent).not.toContain(next.reviewed.documents.letter[0].text);
    expect(f.button('Export Word documents')).toBeUndefined();
    expect(f.button('Retry the same save')).toBeDefined();
    f.check(() => { throw new Error('receipt unavailable'); });
    await f.click('Check this save');
    expect(f.button('Retry the same save')).toBeUndefined();
    expect(f.button('Check this save')).toBeDefined();
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    expect(f.inputs('check_application_packet_save')).toEqual([next.operation, next.operation]);
    expect(f.inputs('save_application_packet')).toEqual([]);
  });

  it('refuses a history or preview contradiction when Check can compare the mounted review and its known rows', async () => {
    const f = fixture();
    let reviewed!: Reviewed;
    f.preview(draft => {
      reviewed = review(draft, current, history.facts);
      return { reviewed, operation: next.operation, questions: [] };
    });
    f.mount(); await wait(); await f.openVersion(2); await f.click('Revise this version');
    await f.click('Review CV and cover letter');
    f.save(() => { throw new Error('Acknowledgement unavailable'); });
    await f.click('Save reviewed version');
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    const exact = { ...next, reviewed };
    const changed = structuredClone(exact);
    changed.reviewed.source.browserObservation!.payload.excerpt = 'Changed observation.';
    const changedWords = structuredClone(exact);
    changedWords.reviewed.documents.cv[0].text = 'Unreviewed words.';
    for (const bad of [{ ...latest, operation: next.operation }, changed, changedWords]) {
      f.check(() => structuredClone(bad));
      await f.click('Check this save');
      expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
      expect(f.button('Check this save')).toBeDefined();
      expect(f.button('Retry the same save')).toBeUndefined();
      expect(f.button('Export Word documents')).toBeUndefined();
      expect(f.host.textContent).not.toContain('Unreviewed words.');
      expect(f.used).not.toHaveBeenCalled();
    }
    f.check(() => structuredClone(exact));
    await f.click('Check this save');
    expect(localStorage.getItem(marker)).toBeNull();
    expect(f.host.textContent).toContain(reviewed.documents.letter[0].text);
    expect(f.inputs('save_application_packet')).toEqual([next.operation]);
    expect(f.inputs('check_application_packet_save')).toEqual(Array.from({ length: 4 }, () => next.operation));
  });

  it('holds a receipt whose reviewed words differ from the accepted preview', async () => {
    const f = fixture(); f.context(() => ({ ...history, history: [] }));
    let reviewed!: Reviewed;
    f.preview((draft) => {
      reviewed = review(draft, current, history.facts);
      return { reviewed, operation: earlier.operation, questions: [] };
    });
    f.save(() => ({ ...earlier, reviewed: { ...reviewed, documents: { ...reviewed.documents,
      cv: [{ style: 'body', text: 'Different words from what the person reviewed.' }] } } }));
    f.mount(); await wait();
    f.fields('Include ' + mapped.contribution)[0].click();
    const motivation = f.fields('Why are you applying?')[0];
    motivation.value = 'I would like to continue stream monitoring.';
    motivation.dispatchEvent(new Event('input', { bubbles: true }));
    f.fields('I approve this motivation for the letter')[0].click();
    f.fields('I confirm my revised wording matches this fact')[0].click();
    await f.click('Review CV and cover letter');
    expect(f.host.textContent).toContain(motivation.value);
    await f.click('Save reviewed version');
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(earlier.operation));
    expect(f.button('Check this save')).toBeDefined();
    expect(f.host.textContent).not.toContain('Different words from what the person reviewed.');
    expect(f.inputs('save_application_packet')).toEqual([earlier.operation]);
    expect(f.used).not.toHaveBeenCalled();
  });
});

describe('Visit ownership while a captured packet is loading', () => {
  it('retains the active Include toggle and other authored wording when an earlier Preview finishes', async () => {
    const f = fixture(); f.mount(); await wait(); await f.openVersion(2); await f.click('Revise this version');
    const delayed = deferred(); f.preview(() => delayed.promise);
    const retainedCv = f.fields('CV wording')[0];
    retainedCv.value = 'My retained wording for the stream network.';
    retainedCv.dispatchEvent(new Event('input', { bubbles: true }));
    f.fields('I confirm my revised wording matches this fact')[0].click();
    await f.click('Review CV and cover letter');
    const sent = f.inputs('preview_application_packet')[0] as PacketDraft;
    expect(sent.facts).toHaveLength(2);
    const includeLabel = 'Include ' + indexed.contribution;
    const include = f.fields(includeLabel)[0] as HTMLInputElement;
    expect(include.disabled).toBe(false);
    expect(include.checked).toBe(true);
    include.focus(); include.click();
    expect(f.fields(includeLabel)[0]).toHaveProperty('checked', false);
    expect(document.activeElement).toBe(f.fields(includeLabel)[0]);
    delayed.resolve({ reviewed: review(sent, current, history.facts), operation: next.operation, questions: [] });
    await wait();
    expect(f.fields(includeLabel)[0]).toHaveProperty('checked', false);
    expect(document.activeElement).toBe(f.fields(includeLabel)[0]);
    expect(f.fields('CV wording')).toHaveLength(1);
    expect(f.fields('CV wording')[0].value).toBe(retainedCv.value);
    expect(f.fields('Cover letter wording')[0].value).toBe(sent.facts[0].letter);
    expect(f.fields('Why are you applying?')[0].value).toBe(sent.narrative);
    expect(f.button('Save reviewed version')).toBeUndefined();
    f.preview(draft => ({ reviewed: review(draft, current, history.facts), operation: next.operation, questions: [] }));
    await f.click('Review CV and cover letter');
    expect(f.inputs('preview_application_packet')).toEqual([sent, { ...sent, facts: [sent.facts[0]] }]);
    expect(f.inputs('save_application_packet')).toEqual([]);
  });

  it('keeps the selected words and earlier view when a delayed history lookup settles during reading', async () => {
    const f = fixture(); f.mount(); await wait(); await f.openVersion(1);
    const delayed = deferred(); f.read(() => delayed.promise);
    await f.openVersion(2);
    const words = earlier.reviewed.documents.letter[0].text;
    const paragraph = [...f.host.querySelectorAll('p')].find((p) => p.textContent === words)!;
    expect(paragraph).toBeDefined();
    const range = document.createRange(); range.selectNodeContents(paragraph);
    document.getSelection()!.removeAllRanges(); document.getSelection()!.addRange(range);
    document.dispatchEvent(new Event('selectionchange'));
    paragraph.dispatchEvent(new Event('copy', { bubbles: true }));
    delayed.resolve(structuredClone(latest)); await wait();
    expect(document.getSelection()?.toString()).toBe(words);
    expect(f.host.textContent).toContain(words);
    expect(f.host.textContent).not.toContain(latest.reviewed.documents.letter[0].text);
    expect(f.inputs('get_application_packet')).toEqual([
      { ...scope, operationId: earlier.operation.operationId }, { ...scope, operationId: latest.operation.operationId },
    ]);
    expect(f.inputs('save_application_packet')).toEqual([]);
  });

  it('allows Back during a delayed lookup and retires the old visit before reopening', async () => {
    const f = fixture(); f.mount(); await wait(); await f.openVersion(1);
    const delayed = deferred(); f.read(() => delayed.promise);
    await f.openVersion(2);
    await f.click('Back to listing');
    expect(f.back).toHaveBeenCalledTimes(1);
    f.read(() => structuredClone(earlier));
    f.mount(); await wait(); await f.openVersion(1);
    delayed.resolve(structuredClone(latest)); await wait();
    expect(f.host.textContent).toContain(earlier.reviewed.documents.letter[0].text);
    expect(f.host.textContent).not.toContain(latest.reviewed.documents.letter[0].text);
    expect(f.inputs('get_application_packet')).toEqual([
      { ...scope, operationId: earlier.operation.operationId }, { ...scope, operationId: latest.operation.operationId },
      { ...scope, operationId: earlier.operation.operationId },
    ]);
    expect(f.inputs('save_application_packet')).toEqual([]);
  });

  it('preserves a newer unresolved operation when a retired visit receives an old Check reply', async () => {
    localStorage.setItem(marker, JSON.stringify(next.operation));
    const f = fixture(); f.mount(); await wait();
    const delayed = deferred(); f.check(() => delayed.promise);
    await f.click('Check this save');
    await f.click('Back to listing');
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    const newer = version(4);
    localStorage.setItem(marker, JSON.stringify(newer.operation));
    f.mount(); await wait();
    delayed.resolve(structuredClone(next)); await wait();
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(newer.operation));
    expect(f.button('Check this save')).toBeDefined();
    expect(f.host.textContent).not.toContain(next.reviewed.documents.letter[0].text);
    f.check(() => structuredClone(newer));
    await f.click('Check this save');
    expect(f.inputs('check_application_packet_save')).toEqual([next.operation, newer.operation]);
    expect(localStorage.getItem(marker)).toBeNull();
    expect(f.host.textContent).toContain(newer.reviewed.documents.letter[0].text);
    expect(f.inputs('save_application_packet')).toEqual([]);
  });
});

describe('Saving an approved Browser review in place', () => {
  async function reviewedVisit(
    origin: 'direct' | 'agent', settlement: (saved: Saved) => unknown, draftKind = 'existing revision',
  ) {
    const f = fixture();
    if (draftKind === 'first version') f.context(() => ({ ...history, history: [] }));
    f.mount(origin);
    await wait();
    if (draftKind === 'first version') {
      f.fields('Include ' + mapped.contribution)[0].click();
      f.fields('I confirm my revised wording matches this fact')[0].click();
    } else {
      await f.openVersion(2);
      await f.click('Revise this version');
    }
    const motivation = f.fields('Why are you applying?')[0];
    if (draftKind !== 'existing revision') {
      motivation.value = 'I would like to continue river monitoring.';
      motivation.dispatchEvent(new Event('input', { bubbles: true }));
      f.fields('I approve this motivation for the letter')[0].click();
    }
    let receipt!: Saved;
    f.preview(draft => {
      receipt = { ...version(draft.baseVersion + 1), reviewed: review(draft, current, history.facts) };
      return { reviewed: receipt.reviewed, operation: receipt.operation, questions: [] };
    });
    await f.click('Review CV and cover letter');
    f.save(() => settlement(receipt));
    const action = f.button('Save reviewed version')!;
    const editor = f.host.querySelector('.packet-editor')!;
    const wording = [...editor.querySelectorAll('p')].find(p => p.textContent === receipt.reviewed.draft.narrative)!;
    expect(wording).toBeDefined();
    return { f, action, editor, wording, receipt };
  }

  it.each([
    ['direct', 'immediate', 'first version'], ['direct', 'delayed', 'edited revision'],
    ['agent', 'immediate', 'edited revision'], ['agent', 'delayed', 'first version'],
  ] as const)('focuses one accepted receipt in %s with a %s response for the %s', async (origin, timing, draftKind) => {
    const reply = deferred();
    const { f, action, editor, wording, receipt } = await reviewedVisit(origin,
      saved => timing === 'delayed' ? reply.promise : saved, draftKind);
    const focusedHeadings: Element[] = [];
    f.host.addEventListener('focusin', ({ target }) => {
      if (target instanceof HTMLHeadingElement) focusedHeadings.push(target);
    });
    const status = editor.querySelector('[role=status]')!;
    action.focus();
    action.click();
    expect(f.host.querySelector('.packet-editor')).toBe(editor);
    expect(document.activeElement).toBe(action);
    expect(wording.isConnected).toBe(true);
    expect(status.textContent).toBe('Saving the reviewed CV and letter…');
    expect(f.host.querySelectorAll('[role=status]')).toHaveLength(1);
    expect(f.button('Check this save')).toBeUndefined();
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(receipt.operation));
    action.click();
    f.button('Return to editing')?.click();
    expect(f.inputs('save_application_packet')).toEqual([receipt.operation]);
    if (timing === 'delayed') reply.resolve(receipt);
    await wait();
    const resultHeading = [...f.host.querySelectorAll('h3')].find(
      item => item.textContent === `CV and letter · Version ${receipt.version} · Latest saved`,
    );
    expect(resultHeading).toBeDefined();
    expect(resultHeading!.getAttribute('tabindex')).toBe('-1');
    expect(document.activeElement).toBe(resultHeading);
    expect(focusedHeadings).toEqual([resultHeading]);
    f.button('Read CV')!.focus();
    await wait();
    expect(document.activeElement).toBe(f.button('Read CV'));
    expect(focusedHeadings).toEqual([resultHeading]);
    expect(f.host.textContent).toContain(receipt.savedAt);
    expect(f.host.textContent).toContain(wording.textContent);
    expect(f.button('Export Word documents')).toBeDefined();
    expect(f.button('Check this save')).toBeUndefined();
    expect(f.inputs('check_application_packet_save')).toEqual([]);
    expect(localStorage.getItem(marker)).toBeNull();
    expect(f.used).not.toHaveBeenCalled();
  });

  it.each(['lost', 'wrong receipt', 'focus and selection', 'newer marker'] as const)(
    'keeps one deliberate recovery after %s', async outcome => {
      const reply = deferred();
      const { f, action, wording, receipt } = await reviewedVisit('direct', async () => {
        const answer = await reply.promise;
        if (outcome === 'lost') throw new Error('Save reply unavailable');
        return answer;
      });
      const back = f.button('Back to listing')!;
      action.focus();
      action.click();
      expect(f.button('Check this save')).toBeUndefined();
      if (outcome === 'focus and selection') {
        back.focus();
        const range = document.createRange();
        range.selectNodeContents(wording);
        document.getSelection()!.removeAllRanges();
        document.getSelection()!.addRange(range);
        expect(document.getSelection()?.toString()).toBe(wording.textContent);
        document.dispatchEvent(new Event('selectionchange'));
      }
      const later = operation(4);
      if (outcome === 'newer marker') localStorage.setItem(marker, JSON.stringify(later));
      reply.resolve(outcome === 'wrong receipt' ? { ...receipt, operation: later } : receipt);
      await wait();
      if (outcome === 'newer marker') {
        expect(f.button('Check this save')).toBeUndefined();
        expect(f.button('Read save status again')).toBeDefined();
        expect(f.host.textContent).toContain(receipt.reviewed.draft.narrative);
        expect(f.host.textContent).toContain('The saved request has changed');
      } else {
        expect(f.button('Check this save')).toBeDefined();
        expect(f.button('Read save status again')).toBeUndefined();
      }
      expect(f.button('Retry the same save')).toBeUndefined();
      expect(f.button('Export Word documents')).toBeUndefined();
      expect(f.inputs('save_application_packet')).toEqual([receipt.operation]);
      expect(f.inputs('check_application_packet_save')).toEqual([]);
      expect(localStorage.getItem(marker)).toBe(JSON.stringify(outcome === 'newer marker' ? later : receipt.operation));
      if (outcome === 'focus and selection') {
        expect(document.activeElement).toBe(back);
        expect(document.getSelection()?.toString()).toBe(wording.textContent);
        document.getSelection()?.removeAllRanges();
      }
      f.button('Save reviewed version')?.click();
      f.button('Return to editing')?.click();
      expect(f.inputs('save_application_packet')).toEqual([receipt.operation]);
      expect(f.fields('Why are you applying?')).toHaveLength(0);
      if (outcome === 'newer marker') {
        await f.click('Read save status again');
        expect(f.host.textContent).not.toContain(receipt.reviewed.draft.narrative);
        expect(f.button('Retry the same save')).toBeUndefined();
        expect(f.button('Export Word documents')).toBeUndefined();
        expect(f.inputs('check_application_packet_save')).toEqual([]);
        expect(f.inputs('save_application_packet')).toEqual([receipt.operation]);
        expect(localStorage.getItem(marker)).toBe(JSON.stringify(later));
        // A crossed reply to the replacement cannot confirm or clear either operation.
        f.check(() => receipt);
        await f.click('Check this save');
        expect(f.inputs('check_application_packet_save')).toEqual([later]);
        expect(f.inputs('save_application_packet')).toEqual([receipt.operation]);
        expect(f.button('Check this save')).toBeDefined();
        expect(f.button('Retry the same save')).toBeUndefined();
        expect(f.button('Export Word documents')).toBeUndefined();
        expect(f.host.textContent).not.toContain(receipt.reviewed.draft.narrative);
        expect(localStorage.getItem(marker)).toBe(JSON.stringify(later));
      } else {
        f.check(() => receipt);
        await f.click('Check this save');
        expect(f.inputs('check_application_packet_save')).toEqual([receipt.operation]);
        expect(f.inputs('save_application_packet')).toEqual([receipt.operation]);
        expect(f.button('Export Word documents')).toBeDefined();
      }
    },
  );

  it.each([
    ['direct', 'pointer'], ['direct', 'Space'], ['agent', 'pointer'], ['agent', 'Space'],
  ] as const)('does not retarget a pending %s Save to Check on %s release', async (origin, input) => {
    const reply = deferred();
    const { f, action, receipt } = await reviewedVisit(origin, () => reply.promise);
    action.focus();
    action.click();
    expect(f.button('Check this save')).toBeUndefined();
    const press = (type: string) => input === 'pointer'
      ? new MouseEvent(type, { bubbles: true, cancelable: true, button: 0 })
      : new KeyboardEvent(type, { bubbles: true, cancelable: true, key: ' ', code: 'Space' });
    action.dispatchEvent(press(input === 'pointer' ? 'pointerdown' : 'keydown'));
    reply.resolve(receipt);
    await wait();
    const check = f.button('Check this save')!;
    expect(check).toBeDefined();
    expect(document.activeElement).toBe(action);
    action.dispatchEvent(press(input === 'pointer' ? 'pointerup' : 'keyup'));
    // jsdom does not synthesize the native click on release. Deliver it to
    // the original pressed node even if it is now marked aria-disabled.
    action.click();
    expect(f.inputs('check_application_packet_save')).toEqual([]);
    expect(f.inputs('save_application_packet')).toEqual([receipt.operation]);
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(receipt.operation));
    f.check(() => receipt);
    check.focus();
    check.dispatchEvent(press(input === 'pointer' ? 'pointerdown' : 'keydown'));
    check.dispatchEvent(press(input === 'pointer' ? 'pointerup' : 'keyup'));
    check.click();
    await wait();
    expect(f.inputs('check_application_packet_save')).toEqual([receipt.operation]);
    expect(f.inputs('save_application_packet')).toEqual([receipt.operation]);
    expect(f.button('Export Word documents')).toBeDefined();
  });

  it.each(['before', 'during'] as const)('leaves text selected %s a reading jump in place', async when => {
    const { f, editor, wording } = await reviewedVisit('direct', saved => saved);
    const jump = f.button('Read CV')!;
    const title = [...editor.querySelectorAll('h3')].find(item => item.textContent === 'CV')!;
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const bounds = vi.spyOn(title, 'getBoundingClientRect').mockReturnValue(
      new DOMRect(10, window.innerHeight + 20, 200, 50),
    );
    const selection = document.getSelection()!;
    const selectWording = () => {
      const range = document.createRange();
      range.selectNodeContents(wording);
      selection.removeAllRanges();
      selection.addRange(range);
    };
    const focusTitle = title.focus.bind(title);
    const focus = vi.spyOn(title, 'focus');
    try {
      jump.focus();
      if (when === 'before') selectWording();
      else {
        // jsdom collapses the selection after both focus events. Finish the real
        // focus first, then select the passage before control returns to Read.
        focus.mockImplementationOnce(options => {
          focusTitle(options);
          selectWording();
        });
      }
      jump.click();
      expect(selection.toString()).toBe(wording.textContent);
      expect(document.activeElement).toBe(when === 'before' ? jump : title);
      expect(scroll).not.toHaveBeenCalled();
      expect(f.inputs('save_application_packet')).toEqual([]);
      selection.removeAllRanges();
      jump.click();
      expect(document.activeElement).toBe(title);
      expect(scroll).toHaveBeenCalledOnce();
    } finally {
      selection.removeAllRanges();
      focus.mockRestore();
      scroll.mockRestore();
      bounds.mockRestore();
    }
  });

  it('keeps held Read activation local and retires both jumps while Save is unresolved', async () => {
    const reply = deferred();
    const { f, action, receipt } = await reviewedVisit('direct', () => reply.promise);
    const readCv = f.button('Read CV')!;
    const readLetter = f.button('Read cover letter')!;
    expect(readCv).toBeDefined();
    expect(readLetter).toBeDefined();
    const key = (node: HTMLElement, type: string, repeat = false) => node.dispatchEvent(new KeyboardEvent(type, {
      key: 'Enter', code: 'Enter', bubbles: true, cancelable: true, repeat,
    }));
    readCv.focus();
    expect(key(readCv, 'keydown')).toBe(true);
    readCv.click();
    expect(document.activeElement?.textContent).toBe('CV');
    action.focus();
    expect(key(action, 'keydown', true)).toBe(false);
    expect(f.inputs('save_application_packet')).toEqual([]);
    key(action, 'keyup');
    expect(key(action, 'keydown')).toBe(true);
    action.click();
    key(action, 'keyup');
    readCv.click();
    readLetter.click();
    expect(document.activeElement).toBe(action);
    expect(f.inputs('save_application_packet')).toEqual([receipt.operation]);
    expect(f.inputs('check_application_packet_save')).toEqual([]);
    reply.resolve(receipt);
    await wait();
    const settledFocus = document.activeElement;
    readLetter.click();
    expect(document.activeElement).toBe(settledFocus);
    expect(f.button('Read cover letter')).toBeDefined();
    expect(f.inputs('export_application_packet')).toEqual([]);
  });

  it('blocks a held Return from invoking Check across a settled uncertain save', async () => {
    const reply = deferred();
    const { f, action } = await reviewedVisit('agent', async () => {
      await reply.promise;
      throw new Error('Save reply unavailable');
    });
    const returnKey = (type: string, repeat = false) => new KeyboardEvent(type, {
      key: 'Enter', code: 'Enter', repeat, bubbles: true, cancelable: true,
    });
    action.focus();
    expect(action.dispatchEvent(returnKey('keydown'))).toBe(true);
    action.click(); // jsdom does not implement native Enter activation.
    reply.resolve(null);
    await wait();
    const check = f.button('Check this save')!;
    expect(check).toBeDefined();
    check.focus();
    expect(check.dispatchEvent(returnKey('keydown', true))).toBe(false);
    expect(f.inputs('check_application_packet_save')).toEqual([]);
    check.dispatchEvent(returnKey('keyup'));
    expect(check.dispatchEvent(returnKey('keydown'))).toBe(true);
    check.click();
    check.dispatchEvent(returnKey('keyup'));
    await wait();
    expect(f.inputs('check_application_packet_save')).toHaveLength(1);
    expect(f.inputs('save_application_packet')).toHaveLength(1);
  });
});

describe('Keeping a verified review when someone else saved first', () => {
  const recover = 'Review against latest version';
  async function conflict() {
    const f = fixture();
    f.mount(); await wait(); await f.openVersion(1); await f.click('Revise this version');
    const words = f.fields('Why are you applying?')[0];
    words.value = 'My motivation after the field interview.';
    words.dispatchEvent(new Event('input', { bubbles: true }));
    f.fields('I approve this motivation for the letter')[0].click();
    await f.click('Review CV and cover letter');
    f.save(() => { throw { code: 'packet_conflict' }; });
    await f.click('Save reviewed version');
    expect(f.inputs('save_application_packet')).toEqual([next.operation]);
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    expect(f.button(recover)).toBeUndefined();
    return f;
  }
  const competing = { ...row(next), operationId: uuid(91) };
  const advanced = { ...history, history: [competing, ...history.history] };

  it('uses the confirmed newer base only after Check and a deliberate new review of the retained words', async () => {
    const f = await conflict();
    f.check(() => { throw { code: 'packet_conflict' }; });
    await f.click('Check this save');
    expect(f.button(recover)).toBeUndefined();
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    f.check(() => null);
    await f.click('Check this save');
    expect(f.button('Retry the same save')).toBeDefined();
    expect(f.inputs('check_application_packet_save')).toEqual([next.operation, next.operation]);
    const reading = deferred();
    f.context(() => reading.promise);
    await f.click(recover);
    f.button('Retry the same save')?.click();
    f.button('Check this save')?.click();
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    reading.resolve(structuredClone(advanced)); await wait();
    expect(f.inputs('check_application_packet_save')).toHaveLength(2);
    expect(f.inputs('save_application_packet')).toEqual([next.operation]);
    expect(localStorage.getItem(marker)).toBeNull();
    expect(f.fields('Why are you applying?')[0].value).toBe('My motivation after the field interview.');
    expect(f.fields('I approve this motivation for the letter')[0]).toHaveProperty('checked', true);
    expect(f.fields('CV wording')[0].value).toBe(earlier.reviewed.draft.facts[0].cv);
    expect(f.button('Save reviewed version')).toBeUndefined();
    expect(f.inputs('preview_application_packet')).toHaveLength(1);
    await f.click('Review CV and cover letter');
    const initial = f.inputs('preview_application_packet')[0] as PacketDraft;
    expect(f.inputs('preview_application_packet')).toEqual([initial, { ...initial, baseVersion: 3 }]);
    expect(f.inputs('save_application_packet')).toHaveLength(1);
    expect(f.inputs('get_application_packet')).toHaveLength(1);
    expect(f.used).not.toHaveBeenCalled();
  });

  it.each([
    ['unchanged base', history],
    ['same operation', { ...history, history: [row(next), ...history.history] }],
    ['missing version at the reviewed base', { ...history, history: [row(version(4)), ...history.history] }],
    ['missing old row', { ...history, history: [competing, row(latest)] }],
    ['changed capture', { ...advanced, postings: [{ ...current, source: { ...current.source, observedAt: next.savedAt } }] }],
  ] as const)('keeps the original marker and no new preview with %s', async (_label, reply) => {
    const f = await conflict(); await f.click('Check this save');
    f.context(() => structuredClone(reply));
    await f.click(recover);
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(next.operation));
    expect(f.button('Check this save')).toBeDefined();
    expect(f.inputs('preview_application_packet')).toHaveLength(1);
    expect(f.inputs('save_application_packet')).toEqual([next.operation]);
    expect(f.fields('Why are you applying?')).toHaveLength(0);
  });

  it('keeps the remembered operation when an older visit loses the marker during proof of the new base', async () => {
    const f = await conflict(); await f.click('Check this save');
    const delayed = deferred(); f.context(() => delayed.promise);
    await f.click(recover);
    const later = JSON.stringify(operation(5));
    localStorage.setItem(marker, later);
    delayed.resolve(structuredClone(advanced)); await wait();
    expect(localStorage.getItem(marker)).toBe(later);
    expect(f.inputs('save_application_packet')).toHaveLength(1);
    expect(f.fields('Why are you applying?')).toHaveLength(0);
  });
});

describe('Reading a packet without losing newer work', () => {
  it('asks before leaving a changed draft and keeps the editor on a canceled or failed choice', async () => {
    const f = fixture(); f.mount(); await wait(); await f.click('Start a new version');
    const field = f.fields('Why are you applying?')[0];
    field.value = 'Compare stream data across two seasons.';
    field.dispatchEvent(new Event('input', { bubbles: true }));
    await f.openVersion(1);
    expect(f.inputs('get_application_packet')).toEqual([]);
    await f.click('Keep editing');
    expect(f.fields('Why are you applying?')[0]).toBe(field);
    await f.click('Start a new version');
    await f.click('Keep editing');
    expect(field.value).toBe('Compare stream data across two seasons.');
    f.read(() => null);
    await f.openVersion(1);
    await f.click('Discard edits and open version 1');
    expect(f.fields('Why are you applying?')[0]).toBe(field);
    expect(field.value).toBe('Compare stream data across two seasons.');
    expect(f.inputs('get_application_packet')).toHaveLength(1);
    expect(f.inputs('save_application_packet')).toEqual([]);
  });

  it.each(['success', 'failure'] as const)('protects the selected live text during late %s and reports once released', async outcome => {
    const f = fixture(); f.mount(); await wait(); await f.openVersion(1);
    const delayed = deferred(); f.read(async () => {
      const result = await delayed.promise;
      if (outcome === 'failure') throw new Error('unavailable');
      return result;
    });
    await f.openVersion(2);
    const message = f.host.querySelector<HTMLElement>('[role=status]')!;
    const before = message.textContent!;
    expect(before.trim()).not.toBe('');
    const range = document.createRange();
    range.selectNodeContents(message);
    document.getSelection()!.removeAllRanges(); document.getSelection()!.addRange(range);
    document.dispatchEvent(new Event('selectionchange'));
    delayed.resolve(structuredClone(latest)); await wait();
    expect(document.getSelection()?.toString()).toBe(before);
    expect(f.host.querySelector('[role=status]')).toBe(message);
    expect(f.host.textContent).toContain(earlier.reviewed.documents.letter[0].text);
    document.getSelection()!.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange')); await wait();
    expect(message.textContent?.trim()).toBeTruthy();
    expect(message.textContent).not.toBe(before);
    expect(f.host.querySelectorAll('[role=status]')).toHaveLength(1);
  });

  it('reports the second export failure without announcing success from the first export', async () => {
    const f = fixture(); f.mount(); await wait(); await f.openVersion(1);
    await f.click('Export Word documents');
    const status = () => f.host.querySelector('[role=status]')?.textContent;
    expect(status()).toContain('local/Frozen CV.docx');
    f.calls.mockRejectedValueOnce(new Error('folder unavailable'));
    await f.click('Export Word documents');
    expect(status()).not.toContain('local/Frozen CV.docx');
    expect(status()).toMatch(/could not|unavailable|failed/i);
    expect(f.inputs('export_application_packet')).toHaveLength(2);
    expect(f.inputs('save_application_packet')).toHaveLength(0);
  });
});
